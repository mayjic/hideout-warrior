use std::cmp::Ordering;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::storage::sha256_hex;

pub const GITHUB_RELEASES_API: &str =
    "https://api.github.com/repos/mayjic/hideout-warrior/releases";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub prerelease: Option<String>,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let cleaned = raw.trim().trim_start_matches(['v', 'V']);
        let (core, pre) = match cleaned.split_once('-') {
            Some((c, p)) => (c, Some(p.split('+').next().unwrap_or(p).to_string())),
            None => (cleaned.split('+').next().unwrap_or(cleaned), None),
        };
        let parts: Vec<&str> = core.split('.').collect();
        if parts.len() != 3 {
            return None;
        }
        let major = parts[0].parse::<u64>().ok()?;
        let minor = parts[1].parse::<u64>().ok()?;
        let patch = parts[2].parse::<u64>().ok()?;
        Some(Self {
            major,
            minor,
            patch,
            prerelease: pre.filter(|s| !s.is_empty()),
        })
    }

    pub fn is_prerelease(&self) -> bool {
        self.prerelease.is_some()
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        match self.major.cmp(&other.major) {
            Ordering::Equal => {}
            ord => return ord,
        }
        match self.minor.cmp(&other.minor) {
            Ordering::Equal => {}
            ord => return ord,
        }
        match self.patch.cmp(&other.patch) {
            Ordering::Equal => {}
            ord => return ord,
        }
        // Per SemVer 2.0.0: a release without prerelease has HIGHER precedence than one with prerelease.
        match (&self.prerelease, &other.prerelease) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) => compare_prerelease(a, b),
        }
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let a_parts: Vec<&str> = a.split('.').collect();
    let b_parts: Vec<&str> = b.split('.').collect();
    for (pa, pb) in a_parts.iter().zip(b_parts.iter()) {
        let ord = match (pa.parse::<u64>(), pb.parse::<u64>()) {
            (Ok(na), Ok(nb)) => na.cmp(&nb),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => pa.cmp(pb),
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    a_parts.len().cmp(&b_parts.len())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub is_prerelease: bool,
    pub release_name: String,
    pub release_notes: String,
    pub html_url: String,
    pub download_url: Option<String>,
    pub expected_sha256: Option<String>,
    pub published_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelfSwapResult {
    pub current_exe: String,
    pub backup_old_exe: String,
    pub sha256_hex: String,
    pub restart_required: bool,
}

/// Checks GitHub Releases for `mayjic/hideout-warrior` and determines whether a newer
/// SemVer release (optionally including prereleases) is available.
pub async fn check_github_release(
    current_version: &str,
    include_prerelease: bool,
) -> Result<UpdateInfo, String> {
    let client = Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("HideoutWarrior/1.0.0")
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let resp = client
        .get(GITHUB_RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("GitHub Releases request failed: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub Releases HTTP {}", resp.status().as_u16()));
    }

    let releases: Vec<Value> = resp
        .json()
        .await
        .map_err(|e| format!("Invalid GitHub Releases JSON: {}", e))?;

    let mut info = select_latest_release(current_version, &releases, include_prerelease)?;

    // If a SHA256SUMS.txt asset exists on the matched release, fetch and parse the checksum.
    if let Some(sums_url) = find_sha256sums_url(&releases, &info.latest_version) {
        if let Ok(sums_resp) = client.get(&sums_url).send().await {
            if sums_resp.status().is_success() {
                if let Ok(sums_text) = sums_resp.text().await {
                    let exe_name = info
                        .download_url
                        .as_deref()
                        .and_then(|u| u.rsplit('/').next())
                        .unwrap_or("hideout-warrior.exe");
                    info.expected_sha256 = parse_sha256sums(&sums_text, exe_name);
                }
            }
        }
    }

    Ok(info)
}

pub fn select_latest_release(
    current_version: &str,
    releases: &[Value],
    include_prerelease: bool,
) -> Result<UpdateInfo, String> {
    let current_sv = SemVer::parse(current_version)
        .ok_or_else(|| format!("Invalid current SemVer '{}'", current_version))?;

    let mut best: Option<(SemVer, &Value)> = None;

    for rel in releases {
        if rel.get("draft").and_then(|v| v.as_bool()).unwrap_or(false) {
            continue;
        }
        let Some(tag) = rel.get("tag_name").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(sv) = SemVer::parse(tag) else {
            continue;
        };
        let is_pre = rel
            .get("prerelease")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
            || sv.is_prerelease();
        if is_pre && !include_prerelease {
            continue;
        }

        let replace = match &best {
            None => true,
            Some((best_sv, _)) => sv > *best_sv,
        };
        if replace {
            best = Some((sv, rel));
        }
    }

    let Some((best_sv, rel)) = best else {
        return Ok(UpdateInfo {
            current_version: current_version.trim_start_matches(['v', 'V']).to_string(),
            latest_version: current_version.trim_start_matches(['v', 'V']).to_string(),
            has_update: false,
            is_prerelease: false,
            release_name: "Up to date".to_string(),
            release_notes: String::new(),
            html_url: "https://github.com/mayjic/hideout-warrior/releases".to_string(),
            download_url: None,
            expected_sha256: None,
            published_at: String::new(),
        });
    };

    let tag = rel
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or(current_version);
    let latest_version = tag.trim_start_matches(['v', 'V']).to_string();
    let is_prerelease = rel
        .get("prerelease")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        || best_sv.is_prerelease();

    let download_url = rel
        .get("assets")
        .and_then(|v| v.as_array())
        .and_then(|assets| {
            assets.iter().find_map(|a| {
                let name = a.get("name")?.as_str()?.to_lowercase();
                if name.ends_with(".exe") {
                    a.get("browser_download_url")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                } else {
                    None
                }
            })
        });

    Ok(UpdateInfo {
        current_version: current_version.trim_start_matches(['v', 'V']).to_string(),
        latest_version,
        has_update: best_sv > current_sv,
        is_prerelease,
        release_name: rel
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(tag)
            .to_string(),
        release_notes: rel
            .get("body")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        html_url: rel
            .get("html_url")
            .and_then(|v| v.as_str())
            .unwrap_or("https://github.com/mayjic/hideout-warrior/releases")
            .to_string(),
        download_url,
        expected_sha256: None,
        published_at: rel
            .get("published_at")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
    })
}

fn find_sha256sums_url(releases: &[Value], latest_version: &str) -> Option<String> {
    releases.iter().find_map(|rel| {
        let tag = rel.get("tag_name")?.as_str()?.trim_start_matches(['v', 'V']);
        if tag != latest_version {
            return None;
        }
        rel.get("assets")?.as_array()?.iter().find_map(|a| {
            let name = a.get("name")?.as_str()?.to_lowercase();
            if name.contains("sha256") {
                a.get("browser_download_url")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            } else {
                None
            }
        })
    })
}

pub fn parse_sha256sums(contents: &str, target_filename: &str) -> Option<String> {
    let target_lower = target_filename.to_lowercase();
    for line in contents.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(file) = parts.next() else {
            continue;
        };
        let cleaned_file = file.trim_start_matches('*').to_lowercase();
        if hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit())
            && (cleaned_file == target_lower || cleaned_file.ends_with(&target_lower))
        {
            return Some(hash.to_lowercase());
        }
    }
    None
}

/// Downloads the updated executable over HTTPS, verifies SHA-256 (if provided),
/// renames the running `.exe` -> `.exe.old`, and moves the new binary into place.
pub async fn download_and_self_swap(
    download_url: &str,
    expected_sha256: Option<&str>,
) -> Result<SelfSwapResult, String> {
    if !download_url.starts_with("https://") {
        return Err("Update download URL must use HTTPS.".to_string());
    }

    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Failed to locate running executable: {}", e))?;

    let client = Client::builder()
        .timeout(Duration::from_secs(180))
        .user_agent("HideoutWarrior/1.0.0")
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let resp = client
        .get(download_url)
        .send()
        .await
        .map_err(|e| format!("Failed to download update: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Update download failed with HTTP {}",
            resp.status().as_u16()
        ));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed to read update payload: {}", e))?;

    if bytes.is_empty() {
        return Err("Downloaded update file was empty.".to_string());
    }

    let actual_sha256 = sha256_hex(&bytes);
    if let Some(expected) = expected_sha256.map(|s| s.trim().to_lowercase()) {
        if !expected.is_empty() && actual_sha256 != expected {
            return Err(format!(
                "SHA-256 checksum mismatch! Expected {}, got {}",
                expected, actual_sha256
            ));
        }
    }

    let new_exe = append_extension(&current_exe, "new");
    let old_exe = append_extension(&current_exe, "old");

    fs::write(&new_exe, &bytes)
        .map_err(|e| format!("Failed to write staged update '{}': {}", new_exe.display(), e))?;

    if old_exe.exists() {
        let _ = fs::remove_file(&old_exe);
    }

    if let Err(e) = fs::rename(&current_exe, &old_exe) {
        let _ = fs::remove_file(&new_exe);
        return Err(format!(
            "Failed to rename running exe '{}' -> '{}': {}",
            current_exe.display(),
            old_exe.display(),
            e
        ));
    }

    if let Err(e) = fs::rename(&new_exe, &current_exe) {
        // Attempt rollback so the user isn't left without an executable.
        let _ = fs::rename(&old_exe, &current_exe);
        let _ = fs::remove_file(&new_exe);
        return Err(format!(
            "Failed to move new exe into place (rolled back): {}",
            e
        ));
    }

    Ok(SelfSwapResult {
        current_exe: current_exe.to_string_lossy().to_string(),
        backup_old_exe: old_exe.to_string_lossy().to_string(),
        sha256_hex: actual_sha256,
        restart_required: true,
    })
}

/// Removes a leftover `<exe>.old` file from a prior self-swap update on boot.
pub fn cleanup_old_exe_on_boot() -> Result<bool, String> {
    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Failed to determine current_exe: {}", e))?;
    let old_exe = append_extension(&current_exe, "old");
    if old_exe.exists() {
        fs::remove_file(&old_exe)
            .map_err(|e| format!("Failed to remove '{}': {}", old_exe.display(), e))?;
        Ok(true)
    } else {
        Ok(false)
    }
}

fn append_extension(path: &PathBuf, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".");
    os.push(suffix);
    PathBuf::from(os)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_semver_ordering() {
        let v100 = SemVer::parse("1.0.0").unwrap();
        let v101_alpha = SemVer::parse("v1.0.1-alpha.1").unwrap();
        let v101_beta = SemVer::parse("1.0.1-beta.1").unwrap();
        let v101_rc1 = SemVer::parse("1.0.1-rc.1").unwrap();
        let v101_rc2 = SemVer::parse("1.0.1-rc.2").unwrap();
        let v101 = SemVer::parse("1.0.1").unwrap();
        let v110 = SemVer::parse("1.1.0").unwrap();

        assert!(v101 > v100);
        assert!(v101_rc1 > v100);
        assert!(v101 > v101_rc2);
        assert!(v101_rc2 > v101_rc1);
        assert!(v101_rc1 > v101_beta);
        assert!(v101_beta > v101_alpha);
        assert!(v110 > v101);
    }

    #[test]
    fn test_prerelease_filtering_and_sha256sums() {
        let releases = vec![
            json!({
                "tag_name": "v1.0.0",
                "name": "v1.0.0 Stable",
                "prerelease": false,
                "draft": false,
                "html_url": "https://github.com/mayjic/hideout-warrior/releases/tag/v1.0.0",
                "published_at": "2026-12-01T00:00:00Z",
                "assets": [{ "name": "hideout-warrior.exe", "browser_download_url": "https://example.com/1.0.0.exe" }]
            }),
            json!({
                "tag_name": "v1.0.1-rc.1",
                "name": "v1.0.1 RC1",
                "prerelease": true,
                "draft": false,
                "html_url": "https://github.com/mayjic/hideout-warrior/releases/tag/v1.0.1-rc.1",
                "published_at": "2026-12-10T00:00:00Z",
                "assets": [{ "name": "hideout-warrior.exe", "browser_download_url": "https://example.com/1.0.1-rc.1.exe" }]
            }),
        ];

        // Stable channel ignores rc.1 -> no update over 1.0.0
        let stable = select_latest_release("1.0.0", &releases, false).unwrap();
        assert!(!stable.has_update);
        assert_eq!(stable.latest_version, "1.0.0");

        // Prerelease channel picks 1.0.1-rc.1 > 1.0.0
        let pre = select_latest_release("1.0.0", &releases, true).unwrap();
        assert!(pre.has_update);
        assert!(pre.is_prerelease);
        assert_eq!(pre.latest_version, "1.0.1-rc.1");
        assert_eq!(
            pre.download_url.as_deref(),
            Some("https://example.com/1.0.1-rc.1.exe")
        );

        let sums = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  hideout-warrior.exe\n";
        assert_eq!(
            parse_sha256sums(sums, "hideout-warrior.exe").as_deref(),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );
    }
}
