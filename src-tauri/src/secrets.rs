use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::storage::{hex_encode, sha256_bytes};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct SecretPayload {
    discord_token: Option<String>,
    discord_webhook_url: Option<String>,
    ai_api_key: Option<String>,
    hub_access_token: String,
    mcp_bearer_token: String,
}

impl fmt::Debug for SecretPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretPayload")
            .field("discord_token", &self.discord_token.as_ref().map(|_| "[REDACTED]"))
            .field(
                "discord_webhook_url",
                &self.discord_webhook_url.as_ref().map(|_| "[REDACTED]"),
            )
            .field("ai_api_key", &self.ai_api_key.as_ref().map(|_| "[REDACTED]"))
            .field("hub_access_token", &"[REDACTED]")
            .field("mcp_bearer_token", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SecretStatus {
    pub has_discord_token: bool,
    pub has_discord_webhook: bool,
    pub has_ai_api_key: bool,
    pub mcp_bearer_token_preview: String,
    pub hub_access_token_preview: String,
    pub encryption_backend: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SecretUpdate {
    pub discord_token: Option<String>,
    pub discord_webhook_url: Option<String>,
    pub ai_api_key: Option<String>,
}

#[derive(Clone)]
pub struct SecretStore {
    path: PathBuf,
    payload: SecretPayload,
}

impl fmt::Debug for SecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretStore")
            .field("path", &self.path)
            .field("status", &self.status())
            .finish()
    }
}

impl SecretStore {
    /// Opens an existing encrypted `secrets.bin` or initializes a new one with
    /// cryptographically random 32-byte hex `mcp_bearer_token` and `hub_access_token`.
    pub fn open_or_init(secrets_path: &Path) -> Result<Self, String> {
        if let Some(parent) = secrets_path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "Failed to create secrets directory '{}': {}",
                    parent.display(),
                    e
                )
            })?;
        }

        let mut needs_save = false;
        let mut payload = if secrets_path.exists() {
            let encrypted = fs::read(secrets_path).map_err(|e| {
                format!(
                    "Failed to read secrets file '{}': {}",
                    secrets_path.display(),
                    e
                )
            })?;
            let plaintext = decrypt_bytes(&encrypted)?;
            serde_json::from_slice::<SecretPayload>(&plaintext)
                .map_err(|e| format!("Failed to deserialize decrypted secrets: {}", e))?
        } else {
            needs_save = true;
            SecretPayload::default()
        };

        if payload.mcp_bearer_token.trim().is_empty() {
            payload.mcp_bearer_token = generate_random_hex_32();
            needs_save = true;
        }
        if payload.hub_access_token.trim().is_empty() {
            payload.hub_access_token = generate_random_hex_32();
            needs_save = true;
        }

        let store = Self {
            path: secrets_path.to_path_buf(),
            payload,
        };
        if needs_save {
            store.persist()?;
        }
        Ok(store)
    }

    fn persist(&self) -> Result<(), String> {
        let plaintext = serde_json::to_vec(&self.payload)
            .map_err(|e| format!("Failed to serialize secrets: {}", e))?;
        let encrypted = encrypt_bytes(&plaintext)?;
        fs::write(&self.path, encrypted).map_err(|e| {
            format!(
                "Failed to write encrypted secrets to '{}': {}",
                self.path.display(),
                e
            )
        })
    }

    pub fn status(&self) -> SecretStatus {
        SecretStatus {
            has_discord_token: self
                .payload
                .discord_token
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false),
            has_discord_webhook: self
                .payload
                .discord_webhook_url
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false),
            has_ai_api_key: self
                .payload
                .ai_api_key
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false),
            mcp_bearer_token_preview: mask_token(&self.payload.mcp_bearer_token),
            hub_access_token_preview: mask_token(&self.payload.hub_access_token),
            encryption_backend: encryption_backend_name().to_string(),
        }
    }

    /// Updates secret fields. Pass `Some("")` to clear a secret, `Some("value")` to set it,
    /// or `None` to leave it unchanged.
    pub fn update(&mut self, patch: SecretUpdate) -> Result<SecretStatus, String> {
        if let Some(val) = patch.discord_token {
            let trimmed = val.trim().to_string();
            self.payload.discord_token = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            };
        }
        if let Some(val) = patch.discord_webhook_url {
            let trimmed = val.trim().to_string();
            self.payload.discord_webhook_url = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            };
        }
        if let Some(val) = patch.ai_api_key {
            let trimmed = val.trim().to_string();
            self.payload.ai_api_key = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            };
        }
        self.persist()?;
        Ok(self.status())
    }

    pub fn regenerate_mcp_token(&mut self) -> Result<String, String> {
        self.payload.mcp_bearer_token = generate_random_hex_32();
        self.persist()?;
        Ok(self.payload.mcp_bearer_token.clone())
    }

    pub fn regenerate_hub_token(&mut self) -> Result<String, String> {
        self.payload.hub_access_token = generate_random_hex_32();
        self.persist()?;
        Ok(self.payload.hub_access_token.clone())
    }

    pub fn discord_token(&self) -> Option<&str> {
        self.payload.discord_token.as_deref()
    }

    pub fn discord_webhook_url(&self) -> Option<&str> {
        self.payload.discord_webhook_url.as_deref()
    }

    pub fn ai_api_key(&self) -> Option<&str> {
        self.payload.ai_api_key.as_deref()
    }

    pub fn mcp_bearer_token(&self) -> &str {
        &self.payload.mcp_bearer_token
    }

    pub fn hub_access_token(&self) -> &str {
        &self.payload.hub_access_token
    }

    pub fn verify_mcp_token(&self, candidate: &str) -> bool {
        constant_time_eq(self.payload.mcp_bearer_token.as_bytes(), candidate.as_bytes())
    }

    pub fn verify_hub_token(&self, candidate: &str) -> bool {
        constant_time_eq(self.payload.hub_access_token.as_bytes(), candidate.as_bytes())
    }
}

/// Generates a cryptographically strong 32-byte (64 hex chars) token using OS CSPRNG via UUIDv4 + SHA-256 whitening.
pub fn generate_random_hex_32() -> String {
    let mut seed = Vec::with_capacity(64);
    for _ in 0..4 {
        seed.extend_from_slice(Uuid::new_v4().as_bytes());
    }
    hex_encode(&sha256_bytes(&seed))
}

pub fn mask_token(token: &str) -> String {
    let trimmed = token.trim();
    if trimmed.len() <= 10 {
        return "••••••••".to_string();
    }
    format!("{}••••{}", &trimmed[..6], &trimmed[trimmed.len() - 4..])
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(windows)]
fn encryption_backend_name() -> &'static str {
    "Windows DPAPI"
}

#[cfg(not(windows))]
fn encryption_backend_name() -> &'static str {
    "Base64 Fallback (Non-Windows)"
}

#[cfg(windows)]
pub fn encrypt_bytes(plaintext: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: plaintext.len() as u32,
        pbData: plaintext.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();

    unsafe {
        CryptProtectData(
            &input,
            windows::core::w!("HideoutWarriorSecrets"),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| format!("DPAPI CryptProtectData failed: {}", e))?;

        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let result = slice.to_vec();
        let _ = LocalFree(HLOCAL(output.pbData as *mut std::ffi::c_void));
        Ok(result)
    }
}

#[cfg(windows)]
pub fn decrypt_bytes(ciphertext: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: ciphertext.len() as u32,
        pbData: ciphertext.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();

    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| format!("DPAPI CryptUnprotectData failed: {}", e))?;

        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let result = slice.to_vec();
        let _ = LocalFree(HLOCAL(output.pbData as *mut std::ffi::c_void));
        Ok(result)
    }
}

#[cfg(not(windows))]
pub fn encrypt_bytes(plaintext: &[u8]) -> Result<Vec<u8>, String> {
    use base64::Engine;
    tracing::warn!("Using non-Windows Base64 fallback for secrets storage");
    Ok(base64::engine::general_purpose::STANDARD
        .encode(plaintext)
        .into_bytes())
}

#[cfg(not(windows))]
pub fn decrypt_bytes(ciphertext: &[u8]) -> Result<Vec<u8>, String> {
    use base64::Engine;
    tracing::warn!("Using non-Windows Base64 fallback for secrets decryption");
    base64::engine::general_purpose::STANDARD
        .decode(ciphertext)
        .map_err(|e| format!("Base64 fallback decode failed: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dpapi_encrypt_decrypt_roundtrip() {
        let secret = b"{\"aiApiKey\":\"sk-test-secret-12345\"}";
        let encrypted = encrypt_bytes(secret).expect("encrypt_bytes failed");
        assert_ne!(encrypted.as_slice(), secret);

        let decrypted = decrypt_bytes(&encrypted).expect("decrypt_bytes failed");
        assert_eq!(decrypted.as_slice(), secret);
    }

    #[test]
    fn test_secret_store_lifecycle_and_masking() {
        let dir = std::env::temp_dir().join(format!("hw-secrets-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("secrets.bin");

        let (mcp_token, hub_token) = {
            let mut store = SecretStore::open_or_init(&path).unwrap();
            assert_eq!(store.mcp_bearer_token().len(), 64);
            assert_eq!(store.hub_access_token().len(), 64);
            assert_ne!(store.mcp_bearer_token(), store.hub_access_token());

            let status = store
                .update(SecretUpdate {
                    discord_token: Some("bot-token-abc".to_string()),
                    discord_webhook_url: Some("https://discord.com/api/webhooks/1/2".to_string()),
                    ai_api_key: Some("sk-openlux-test".to_string()),
                })
                .unwrap();

            assert!(status.has_discord_token);
            assert!(status.has_discord_webhook);
            assert!(status.has_ai_api_key);
            assert!(status.mcp_bearer_token_preview.contains("••••"));
            assert!(!status.mcp_bearer_token_preview.contains(store.mcp_bearer_token()));

            (
                store.mcp_bearer_token().to_string(),
                store.hub_access_token().to_string(),
            )
        };

        // Raw file must NOT contain plaintext secrets.
        let raw_file = fs::read(&path).unwrap();
        let raw_lossy = String::from_utf8_lossy(&raw_file);
        assert!(!raw_lossy.contains("sk-openlux-test"));
        assert!(!raw_lossy.contains("bot-token-abc"));

        // Reopen and verify persistence & verification.
        let reopened = SecretStore::open_or_init(&path).unwrap();
        assert!(reopened.verify_mcp_token(&mcp_token));
        assert!(!reopened.verify_mcp_token("wrong-token"));
        assert!(reopened.verify_hub_token(&hub_token));
        assert_eq!(reopened.ai_api_key(), Some("sk-openlux-test"));
        assert_eq!(reopened.discord_token(), Some("bot-token-abc"));

        let _ = fs::remove_dir_all(&dir);
    }
}
