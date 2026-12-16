import { useEffect, useMemo, useRef, useState } from 'react';
import {
  Bot,
  Camera,
  CheckCircle2,
  Copy,
  Database,
  Download,
  ExternalLink,
  FolderOpen,
  Lock,
  RefreshCw,
  Send,
  Server,
  Shield,
  Sparkles,
} from 'lucide-react';
import {
  Badge,
  Button,
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
  FormField,
  Input,
  Select,
  Switch,
  Tabs,
} from '@/components/ui';
import { api, isTauri } from '@/lib/api';
import { copyToClipboard, formatAge, formatBytes } from '@/lib/format';
import type {
  AiProtocol,
  AiToolMode,
  AppConfig,
  DiscordMode,
  LeagueInfo,
  RuntimeInfo,
  SecretStatus,
  ServerMode,
  StorageInfo,
  UpdateInfo,
} from '@/types';

export interface SettingsPageProps {
  config: AppConfig;
  secrets: SecretStatus;
  runtime: RuntimeInfo;
  storage: StorageInfo;
  availableLeagues: LeagueInfo[];
  onSaveConfig: (next: AppConfig) => Promise<boolean>;
  onSelectLeague: (league: string) => Promise<void>;
  onSecretsUpdated: (next: SecretStatus) => void;
  onNotify: (msg: string, tone?: 'gold' | 'emerald' | 'rose' | 'zinc') => void;
}

type SettingsTab = 'general' | 'discord' | 'ai-mcp' | 'storage';

export function SettingsPage({
  config,
  secrets,
  runtime,
  storage,
  availableLeagues,
  onSaveConfig,
  onSelectLeague,
  onSecretsUpdated,
  onNotify,
}: SettingsPageProps) {
  const [activeTab, setActiveTab] = useState<SettingsTab>('general');
  const [draft, setDraft] = useState<AppConfig>(config);
  const [isDirty, setIsDirty] = useState(false);
  const lastConfigJsonRef = useRef<string>(JSON.stringify(config));
  const [savingConfig, setSavingConfig] = useState(false);

  useEffect(() => {
    const incoming = JSON.stringify(config);
    if (incoming !== lastConfigJsonRef.current && !isDirty) {
      setDraft(config);
      lastConfigJsonRef.current = incoming;
    }
  }, [config, isDirty]);

  const updateField = <K extends keyof AppConfig>(key: K, val: AppConfig[K]) => {
    setIsDirty(true);
    setDraft((prev) => ({ ...prev, [key]: val }));
  };

  // Updates state
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [installingUpdate, setInstallingUpdate] = useState(false);

  // Secret inputs (never pre-populated with plaintext)
  const [discordSecretInput, setDiscordSecretInput] = useState('');
  const [aiApiKeyInput, setAiApiKeyInput] = useState('');
  const [savingSecret, setSavingSecret] = useState(false);
  const [testingDiscord, setTestingDiscord] = useState(false);

  // AI & MCP state
  const [models, setModels] = useState<string[]>([]);
  const [modelSearch, setModelSearch] = useState('');
  const [fetchingModels, setFetchingModels] = useState(false);
  const [testingAi, setTestingAi] = useState(false);
  const [aiTestMsg, setAiTestMsg] = useState<string | null>(null);
  const [copyingMcp, setCopyingMcp] = useState(false);

  // Storage / diagnostics
  const [savingSnapshot, setSavingSnapshot] = useState(false);
  const [verifyingBackup, setVerifyingBackup] = useState<string | null>(null);

  const filteredModels = useMemo(() => {
    const q = modelSearch.trim().toLowerCase();
    if (!q) return models;
    return models.filter((m) => m.toLowerCase().includes(q));
  }, [models, modelSearch]);

  async function persistDraft(override?: AppConfig) {
    const payload = override ?? draft;
    setSavingConfig(true);
    try {
      // A rejected save keeps the draft dirty; the app-level handler already reported why.
      if (!(await onSaveConfig(payload))) return;
      setIsDirty(false);
      lastConfigJsonRef.current = JSON.stringify(payload);
      onNotify('Settings saved.', 'emerald');
    } finally {
      setSavingConfig(false);
    }
  }

  async function handleCheckUpdates() {
    setCheckingUpdate(true);
    try {
      const info = await api.checkForUpdates(draft.prereleaseChannel);
      setUpdateInfo(info);
      onNotify(
        info.updateAvailable
          ? `Update available: v${info.latestVersion}`
          : `Running latest version (v${info.currentVersion}).`,
        info.updateAvailable ? 'gold' : 'emerald'
      );
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Update check failed';
      onNotify(msg, 'rose');
    } finally {
      setCheckingUpdate(false);
    }
  }

  async function handleInstallUpdate() {
    if (!updateInfo?.downloadUrl) return;
    setInstallingUpdate(true);
    try {
      const res = await api.installUpdate(
        updateInfo.downloadUrl,
        updateInfo.expectedSha256
      );
      onNotify(res.status || 'Update downloaded and staged. Restarting...', 'emerald');
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Update install failed';
      onNotify(msg, 'rose');
    } finally {
      setInstallingUpdate(false);
    }
  }

  async function handleSaveDiscordSecret() {
    const trimmed = discordSecretInput.trim();
    if (!trimmed) {
      onNotify('Enter a Bot Token or Webhook URL first.', 'rose');
      return;
    }
    const key =
      draft.discordMode === 'webhook' ? 'discord_webhook_url' : 'discord_token';
    setSavingSecret(true);
    try {
      const status = await api.saveSecret(key, trimmed);
      onSecretsUpdated(status);
      setDiscordSecretInput('');
      if (
        draft.discordMode !== config.discordMode ||
        draft.discordChannelId !== config.discordChannelId
      ) {
        await persistDraft(draft);
      }
      onNotify('Discord credential sealed via Windows DPAPI.', 'emerald');
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Failed to save credential';
      onNotify(msg, 'rose');
    } finally {
      setSavingSecret(false);
    }
  }

  async function handleTestDiscordBoard() {
    setTestingDiscord(true);
    try {
      const res = await api.postDiscordBoard();
      const nextDraft = { ...draft, discordMessageId: res.messageId };
      setDraft(nextDraft);
      onNotify(`Discord Board test succeeded (Message #${res.messageId}).`, 'emerald');
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Discord test failed';
      onNotify(msg, 'rose');
    } finally {
      setTestingDiscord(false);
    }
  }

  async function handleSaveAiApiKey() {
    const trimmed = aiApiKeyInput.trim();
    if (!trimmed) {
      onNotify('Enter an API key first.', 'rose');
      return;
    }
    setSavingSecret(true);
    try {
      const status = await api.saveSecret('ai_api_key', trimmed);
      onSecretsUpdated(status);
      setAiApiKeyInput('');
      onNotify('AI API Key sealed via Windows DPAPI.', 'emerald');
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Failed to save AI API key';
      onNotify(msg, 'rose');
    } finally {
      setSavingSecret(false);
    }
  }

  async function handleFetchModels() {
    setFetchingModels(true);
    try {
      await onSaveConfig(draft);
      const list = await api.fetchAiModels();
      setModels(list);
      onNotify(`Fetched ${list.length} models from provider.`, 'emerald');
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Could not fetch models';
      onNotify(msg, 'rose');
    } finally {
      setFetchingModels(false);
    }
  }

  async function handleTestAiConnection() {
    setTestingAi(true);
    setAiTestMsg(null);
    try {
      await onSaveConfig(draft);
      const res = await api.testAiConnection();
      setAiTestMsg(
        res.ok
          ? `Connected (${res.latencyMs} ms) — ${res.message}`
          : `Connection failed — ${res.message}`
      );
      onNotify(
        res.ok ? `AI provider ready (${res.latencyMs} ms).` : res.message,
        res.ok ? 'emerald' : 'rose'
      );
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'AI connection test failed';
      setAiTestMsg(msg);
      onNotify(msg, 'rose');
    } finally {
      setTestingAi(false);
    }
  }

  async function handleCopyMcpConfig() {
    setCopyingMcp(true);
    try {
      const cfg = await api.getMcpClientConfig();
      const ok = await copyToClipboard(cfg);
      onNotify(
        ok ? 'Copied MCP JSON config (Claude / Cursor / Antigravity) to clipboard.' : 'MCP config ready.',
        'emerald'
      );
    } catch {
      const fallback = JSON.stringify(
        {
          mcpServers: {
            'hideout-warrior': {
              url: `http://127.0.0.1:${draft.hubPort}/mcp`,
              headers: {
                Authorization: `Bearer ${secrets.mcpBearerTokenPreview || '<YOUR_MCP_TOKEN>'}`,
              },
            },
          },
        },
        null,
        2
      );
      await copyToClipboard(fallback);
      onNotify('Copied local MCP template config to clipboard.', 'gold');
    } finally {
      setCopyingMcp(false);
    }
  }

  async function handleOpenRouterPkce() {
    try {
      const { authUrl } = await api.startOpenRouterPkce();
      window.open(authUrl, '_blank', 'noopener,noreferrer');
      onNotify('Opened OpenRouter PKCE sign-in in your browser.', 'gold');
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'OpenRouter PKCE unavailable';
      onNotify(msg, 'rose');
    }
  }

  async function handleSaveDebugSnapshot() {
    setSavingSnapshot(true);
    try {
      const res = await api.saveDebugSnapshot('settings-diag');
      onNotify(`Debug snapshot saved to ${res.path}`, 'emerald');
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Debug snapshot failed';
      onNotify(msg, 'rose');
    } finally {
      setSavingSnapshot(false);
    }
  }

  async function handleOpenLogs() {
    try {
      await api.openLogsFolder();
      onNotify('Opened rotating logs folder.', 'zinc');
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Could not open logs folder';
      onNotify(msg, 'rose');
    }
  }

  async function handleVerifyBackup(filename: string) {
    setVerifyingBackup(filename);
    try {
      const res = await api.verifyDbBackup(filename);
      onNotify(res.message, res.ok ? 'emerald' : 'rose');
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Backup check failed';
      onNotify(msg, 'rose');
    } finally {
      setVerifyingBackup(null);
    }
  }

  const headlessCmd = `hideout-warrior.exe --headless --port ${draft.hubPort} --bind 0.0.0.0`;

  return (
    <div className="flex flex-col gap-[18px]">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <Tabs<SettingsTab>
          value={activeTab}
          onChange={setActiveTab}
          tabs={[
            { id: 'general', label: 'General & Updates' },
            { id: 'discord', label: 'Discord Board & Security' },
            {
              id: 'ai-mcp',
              label: 'AI & MCP',
              icon: <Sparkles className="h-3.5 w-3.5" />,
            },
            { id: 'storage', label: 'Data & Storage' },
          ]}
        />

        <div className="flex items-center gap-2">
          {isDirty && <Badge variant="amber">Unsaved</Badge>}
          <Button
            variant="gold"
            size="sm"
            disabled={savingConfig}
            onClick={() => void persistDraft()}
          >
            <CheckCircle2 className="h-3.5 w-3.5" />
            {savingConfig ? 'Saving...' : 'Save Changes'}
          </Button>
        </div>
      </div>

      {/* Tab 5.1: General & Updates */}
      {activeTab === 'general' && (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
          {/* App Version & Updater */}
          <Card>
            <CardHeader>
              <div>
                <CardTitle>Application Version &amp; GitHub Releases</CardTitle>
                <CardDescription>
                  Signed single-binary releases verified via SHA-256 manifest.
                </CardDescription>
              </div>
              <Badge variant="gold" className="mono">
                v{runtime.version}
              </Badge>
            </CardHeader>
            <CardContent className="flex flex-col gap-4">
              <FormField label="Active PoE 2 League">
                <Select
                  value={draft.league}
                  onChange={(e) => {
                    const nextLeague = e.target.value;
                    updateField('league', nextLeague);
                    void onSelectLeague(nextLeague);
                  }}
                >
                  {Array.from(
                    new Set([draft.league, ...availableLeagues.map((l) => l.name)].filter(Boolean))
                  ).map((name) => {
                    const info = availableLeagues.find((l) => l.name === name);
                    return (
                      <option key={name} value={name}>
                        {name}
                        {info?.isCurrent ? ' (Current)' : ''}
                      </option>
                    );
                  })}
                </Select>
              </FormField>

              <Switch
                checked={draft.prereleaseChannel}
                onCheckedChange={(v) => {
                  const next = { ...draft, prereleaseChannel: v };
                  setDraft(next);
                  void persistDraft(next);
                }}
                label="Include Pre-Release Channel"
                description="Opt into release candidates and beta builds from GitHub Releases."
              />

              <div className="flex flex-wrap items-center justify-between gap-2 rounded-[9px] border border-[#27272a] bg-[#0c0c0e] px-3.5 py-2.5 text-[12px]">
                <span className="text-[#a1a1aa]">
                  {updateInfo
                    ? updateInfo.updateAvailable
                      ? `New build available: v${updateInfo.latestVersion}${
                          updateInfo.isPrerelease ? ' (Pre-release)' : ''
                        }`
                      : `Up to date — v${updateInfo.currentVersion}`
                    : `Running Hideout Warrior v${runtime.version}`}
                </span>
                <div className="flex items-center gap-2">
                  <Button
                    size="sm"
                    variant="default"
                    disabled={checkingUpdate}
                    onClick={() => void handleCheckUpdates()}
                  >
                    <RefreshCw className={`h-3 w-3 ${checkingUpdate ? 'animate-spin' : ''}`} />
                    Check Updates
                  </Button>
                  {updateInfo?.updateAvailable && updateInfo.downloadUrl && (
                    <Button
                      size="sm"
                      variant="gold"
                      disabled={installingUpdate}
                      onClick={() => void handleInstallUpdate()}
                    >
                      <Download className="h-3 w-3" />
                      {installingUpdate ? 'Updating...' : '1-Click Update'}
                    </Button>
                  )}
                </div>
              </div>
            </CardContent>
          </Card>

          {/* Runtime & Single-Instance */}
          <Card>
            <CardHeader>
              <div>
                <CardTitle>Runtime Environment &amp; Single-Instance</CardTitle>
                <CardDescription>
                  Single-instance mutex lock and display DPI telemetry.
                </CardDescription>
              </div>
              <Badge variant="emerald">DPI V2 Aware</Badge>
            </CardHeader>
            <CardContent className="flex flex-col gap-3 text-[12px]">
              <div className="flex items-center justify-between">
                <span className="text-[#71717a]">Single-Instance Lock</span>
                <Badge variant={runtime.singleInstanceActive ? 'emerald' : 'amber'}>
                  {runtime.singleInstanceActive
                    ? `Mutex Active · PID ${runtime.pid}`
                    : 'Not Locked'}
                </Badge>
              </div>
              <div className="flex items-center justify-between">
                <span className="text-[#71717a]">Transport Mode</span>
                <Badge variant={isTauri() ? 'gold' : 'indigo'}>
                  {isTauri() ? 'Tauri Desktop IPC' : 'Browser WebUI (HTTP)'}
                </Badge>
              </div>
              <div className="flex items-center justify-between">
                <span className="text-[#71717a]">PoE 2 Window</span>
                <span className="mono text-[#fafafa]">
                  {runtime.poe2Attached
                    ? `${runtime.windowWidth}×${runtime.windowHeight} @ ${Math.round(
                        runtime.dpiScale * 100
                      )}%`
                    : 'Waiting for PoE 2...'}
                </span>
              </div>
            </CardContent>
          </Card>

          {/* Server Mode & Tailscale Hub */}
          <Card className="lg:col-span-2">
            <CardHeader>
              <div>
                <CardTitle>
                  <Server className="h-4 w-4 text-[#d4af37]" />
                  <span>Server Mode &amp; Remote Tailscale Hub</span>
                </CardTitle>
                <CardDescription>
                  Run standalone on this PC or connect to a remote headless Hideout Warrior Hub over Tailscale.
                </CardDescription>
              </div>
              <Badge variant="gold">
                {draft.serverMode === 'standalone' ? 'Standalone' : 'Remote Hub'}
              </Badge>
            </CardHeader>
            <CardContent className="grid grid-cols-1 gap-4 lg:grid-cols-2">
              <div className="flex flex-col gap-3.5">
                <FormField label="Server Mode">
                  <Select
                    value={draft.serverMode}
                    onChange={(e) =>
                      updateField('serverMode', e.target.value as ServerMode)
                    }
                  >
                    <option value="standalone">Standalone (Local SQLite + Embedded Server)</option>
                    <option value="remote_hub">Remote Tailscale Hub (Sync Live Scans to Hub)</option>
                  </Select>
                </FormField>

                <div className="grid grid-cols-3 gap-2.5">
                  <FormField label="Remote Hub URL" className="col-span-2">
                    <Input
                      mono
                      value={draft.hubUrl}
                      onChange={(e) => updateField('hubUrl', e.target.value)}
                      placeholder="http://100.64.0.12:8765"
                      disabled={draft.serverMode !== 'remote_hub'}
                    />
                  </FormField>
                  <FormField label="Bridge proof freshness (minutes)">
                    <Input
                      mono
                      type="number"
                      min={1}
                      max={60}
                      value={draft.bridgeProofTtlMinutes ?? 5}
                      onChange={(e) =>
                        updateField('bridgeProofTtlMinutes', Number(e.target.value) || 1)
                      }
                    />
                  </FormField>
                  <FormField label="Local Port">
                    <Input
                      mono
                      type="number"
                      min={1024}
                      max={65535}
                      value={draft.hubPort}
                      onChange={(e) =>
                        updateField('hubPort', Number(e.target.value) || 8765)
                      }
                    />
                  </FormField>
                </div>

                <Switch
                  checked={draft.bindTailscale}
                  onCheckedChange={(v) => updateField('bindTailscale', v)}
                  label="Bind Embedded WebUI to Tailscale / LAN (0.0.0.0)"
                  description="Allows opening the exact same dashboard from Chrome or your phone over Tailscale."
                />
              </div>

              <div className="flex flex-col justify-between gap-3 rounded-[10px] border border-[#27272a] bg-[#0c0c0e] p-4">
                <div>
                  <div className="flex items-center justify-between">
                    <span className="text-[12.5px] font-semibold text-[#fafafa]">
                      Headless 24/7 Server Mode
                    </span>
                    <Badge variant="zinc" className="mono">
                      --headless
                    </Badge>
                  </div>
                  <p className="mt-1 text-[11.5px] text-[#71717a]">
                    Run the exact same binary on a mini-PC or VPS without a GUI to keep GGG 1h, Poe2Scout, Discord Board, and WebUI online 24/7:
                  </p>
                  <pre className="mono mt-2.5 overflow-x-auto rounded-[7px] border border-[#1e1e22] bg-[#141417] px-3 py-2 text-[11.5px] text-[#e5c354]">
                    {headlessCmd}
                  </pre>
                </div>
                <div className="flex justify-end">
                  <Button
                    size="sm"
                    onClick={async () => {
                      await copyToClipboard(headlessCmd);
                      onNotify('Copied headless CLI command.', 'gold');
                    }}
                  >
                    <Copy className="h-3 w-3" />
                    Copy CLI Command
                  </Button>
                </div>
              </div>
            </CardContent>
          </Card>
        </div>
      )}

      {/* Tab 5.2: Discord Board & Security */}
      {activeTab === 'discord' && (
        <Card>
          <CardHeader>
            <div>
              <CardTitle>Board-Only Discord Integration &amp; DPAPI Security</CardTitle>
              <CardDescription>
                Maintains a single hourly market board embed by editing one message in-place.
              </CardDescription>
            </div>
            <Badge variant="emerald">
              <Lock className="h-3 w-3" />
              Windows DPAPI Encrypted
            </Badge>
          </CardHeader>

          <CardContent className="flex flex-col gap-4">
            <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
              <FormField label="Discord Delivery Mode">
                <Select
                  value={draft.discordMode}
                  onChange={(e) =>
                    updateField('discordMode', e.target.value as DiscordMode)
                  }
                >
                  <option value="off">Off (Disabled)</option>
                  <option value="webhook">Webhook URL (In-Place Edit)</option>
                  <option value="bot">Bot Token (Channel Message PATCH)</option>
                </Select>
              </FormField>

              <FormField label="Update Interval (Minutes)">
                <Input
                  mono
                  type="number"
                  min={15}
                  max={720}
                  value={draft.discordIntervalMins}
                  onChange={(e) =>
                    updateField('discordIntervalMins', Number(e.target.value) || 60)
                  }
                />
              </FormField>

              <div className="flex items-end">
                <div className="flex w-full items-center justify-between rounded-[8px] border border-[#27272a] bg-[#0c0c0e] px-3 py-2 text-[12px]">
                  <span className="text-[#71717a]">Vault Status</span>
                  <Badge
                    variant={
                      (draft.discordMode === 'webhook'
                        ? secrets.hasDiscordWebhook
                        : secrets.hasDiscordToken)
                        ? 'emerald'
                        : 'zinc'
                    }
                  >
                    {(draft.discordMode === 'webhook'
                      ? secrets.hasDiscordWebhook
                      : secrets.hasDiscordToken)
                      ? 'Sealed in DPAPI'
                      : 'Not Configured'}
                  </Badge>
                </div>
              </div>
            </div>

            {draft.discordMode !== 'off' && (
              <>
                <FormField
                  label={
                    draft.discordMode === 'webhook'
                      ? 'Discord Webhook URL (Masked)'
                      : 'Discord Bot Token (Masked)'
                  }
                  hint={
                    <span className="inline-flex items-center gap-1 text-[#34d399]">
                      <Shield className="h-3 w-3" />
                      Encrypted via Windows DPAPI — never stored in plaintext
                    </span>
                  }
                >
                  <div className="flex gap-2">
                    <Input
                      mono
                      type="password"
                      value={discordSecretInput}
                      onChange={(e) => setDiscordSecretInput(e.target.value)}
                      placeholder={
                        (draft.discordMode === 'webhook'
                          ? secrets.hasDiscordWebhook
                          : secrets.hasDiscordToken)
                          ? '•••••••••••••••••••••••• (Stored encrypted — paste to rotate)'
                          : draft.discordMode === 'webhook'
                            ? 'https://discord.com/api/webhooks/...'
                            : 'Paste Discord Bot Token...'
                      }
                    />
                    <Button
                      variant="gold"
                      disabled={savingSecret || !discordSecretInput.trim()}
                      onClick={() => void handleSaveDiscordSecret()}
                    >
                      <Lock className="h-3.5 w-3.5" />
                      Save Sealed
                    </Button>
                  </div>
                </FormField>

                <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
                  <FormField label="Channel ID (Required for Bot Mode)">
                    <Input
                      mono
                      value={draft.discordChannelId}
                      onChange={(e) => updateField('discordChannelId', e.target.value)}
                      placeholder="1348902114908774420"
                    />
                  </FormField>
                  <FormField label="Saved Message ID (Auto-filled on First Post)">
                    <Input
                      mono
                      value={draft.discordMessageId}
                      onChange={(e) => updateField('discordMessageId', e.target.value)}
                      placeholder="Leave blank to create new pin target"
                    />
                  </FormField>
                </div>

                <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
                  <div className="rounded-[9px] border border-[#27272a] bg-[#0c0c0e] px-3.5 py-2.5">
                    <Switch
                      checked={draft.discordQuietEnabled ?? true}
                      onCheckedChange={(v) => updateField('discordQuietEnabled', v)}
                      label="Quiet Hours"
                      description="Pause Discord edits overnight (local time)."
                    />
                  </div>
                  <div className="grid grid-cols-2 gap-3">
                    <FormField label="Quiet Start Hour (0-23)">
                      <Input
                        mono
                        type="number"
                        min={0}
                        max={23}
                        value={draft.discordQuietStartHour}
                        onChange={(e) =>
                          updateField('discordQuietStartHour', Number(e.target.value) || 0)
                        }
                      />
                    </FormField>
                    <FormField label="Quiet End Hour (0-23)">
                      <Input
                        mono
                        type="number"
                        min={0}
                        max={23}
                        value={draft.discordQuietEndHour}
                        onChange={(e) =>
                          updateField('discordQuietEndHour', Number(e.target.value) || 0)
                        }
                      />
                    </FormField>
                  </div>
                </div>
              </>
            )}

            <div className="flex items-center justify-between border-t border-[#1e1e22] pt-3">
              <span className="text-[12px] text-[#71717a]">
                Single message in-place PATCH prevents Discord notification fatigue.
              </span>
              <Button
                variant="gold"
                disabled={testingDiscord || draft.discordMode === 'off'}
                onClick={() => void handleTestDiscordBoard()}
              >
                <Send className="h-3.5 w-3.5" />
                {testingDiscord ? 'Posting...' : 'Test Board Post'}
              </Button>
            </div>
          </CardContent>
        </Card>
      )}

      {/* Tab 5.3: AI & MCP */}
      {activeTab === 'ai-mcp' && (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
          {/* Local MCP Server Card */}
          <Card>
            <CardHeader>
              <div>
                <CardTitle>Local Read-Only MCP Server</CardTitle>
                <CardDescription>
                  Connect Claude Desktop, Cursor, or Antigravity directly to your live PoE 2 books &amp; wallet.
                </CardDescription>
              </div>
              <Badge variant={draft.mcpEnabled ? 'emerald' : 'zinc'}>
                {draft.mcpEnabled ? 'MCP Ready' : 'Disabled'}
              </Badge>
            </CardHeader>
            <CardContent className="flex flex-col gap-4">
              <Switch
                checked={draft.mcpEnabled}
                onCheckedChange={(v) => updateField('mcpEnabled', v)}
                label="Enable Local MCP Endpoint"
                description={`Exposes 5 strictly read-only PoE 2 tools on http://127.0.0.1:${draft.hubPort}/mcp`}
              />

              <div className="rounded-[9px] border border-[#27272a] bg-[#0c0c0e] p-3 text-[12px]">
                <div className="flex items-center justify-between">
                  <span className="text-[#71717a]">Endpoint</span>
                  <span className="mono text-[#fafafa]">
                    http://127.0.0.1:{draft.hubPort}/mcp
                  </span>
                </div>
                <div className="mt-2 flex items-center justify-between">
                  <span className="text-[#71717a]">Bearer Token (DPAPI)</span>
                  <span className="mono text-[#e5c354]">
                    {secrets.mcpBearerTokenPreview || 'Generated on startup'}
                  </span>
                </div>
              </div>

              <div className="flex flex-wrap items-center gap-2">
                <Button
                  variant="gold"
                  size="sm"
                  disabled={copyingMcp}
                  onClick={() => void handleCopyMcpConfig()}
                >
                  <Copy className="h-3.5 w-3.5" />
                  Copy MCP Config
                </Button>
              </div>

              <div className="border-t border-[#1e1e22] pt-3">
                <Switch
                  checked={draft.allowBrowserAiChat}
                  onCheckedChange={(v) => updateField('allowBrowserAiChat', v)}
                  label="Allow Browser WebUI AI Chat (Opt-In)"
                  description="Off by default for security. Enabling MCP and saving a compat provider Base URL + Model ID unlocks the in-app AI Chat drawer and Advisor tab."
                />
              </div>
            </CardContent>
          </Card>

          {/* In-App AI Advisor Provider Card */}
          <Card>
            <CardHeader>
              <div>
                <CardTitle>
                  <Bot className="h-4 w-4 text-[#d4af37]" />
                  <span>AI Advisor Provider &amp; Model</span>
                </CardTitle>
                <CardDescription>
                  Connect any OpenAI-compat, Anthropic-compat, or Gemini-compat endpoint (HTTPS or local HTTP).
                </CardDescription>
              </div>
              <Badge variant={secrets.hasAiApiKey ? 'emerald' : 'zinc'}>
                {secrets.hasAiApiKey ? 'Key Sealed' : 'No Key'}
              </Badge>
            </CardHeader>
            <CardContent className="flex flex-col gap-3.5">
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <FormField label="AI Protocol">
                  <Select
                    value={draft.aiProtocol}
                    onChange={(e) =>
                      updateField('aiProtocol', e.target.value as AiProtocol)
                    }
                  >
                    <option value="openai">OpenAI-compat</option>
                    <option value="anthropic">Anthropic-compat</option>
                    <option value="gemini">Gemini-compat</option>
                  </Select>
                </FormField>

                <FormField label="Tool Calling Mode">
                  <Select
                    value={draft.aiToolMode}
                    onChange={(e) =>
                      updateField('aiToolMode', e.target.value as AiToolMode)
                    }
                  >
                    <option value="auto">Auto (Tools w/ Snapshot Fallback)</option>
                    <option value="snapshot">Snapshot Context (Universal)</option>
                  </Select>
                </FormField>
              </div>

              <FormField label="Provider Base URL (HTTPS or Localhost/Tailscale)">
                <Input
                  mono
                  value={draft.aiBaseUrl}
                  onChange={(e) => updateField('aiBaseUrl', e.target.value)}
                  placeholder="https://api.example.com/v1"
                />
              </FormField>

              <FormField
                label="API Key (DPAPI Encrypted)"
                hint={
                  <button
                    type="button"
                    onClick={() => void handleOpenRouterPkce()}
                    className="inline-flex items-center gap-1 text-[#e5c354] hover:underline cursor-pointer"
                  >
                    Connect OpenRouter (PKCE)
                    <ExternalLink className="h-3 w-3" />
                  </button>
                }
              >
                <div className="flex gap-2">
                  <Input
                    mono
                    type="password"
                    value={aiApiKeyInput}
                    onChange={(e) => setAiApiKeyInput(e.target.value)}
                    placeholder={
                      secrets.hasAiApiKey
                        ? '•••••••••••••••••••• (Sealed in DPAPI — paste to replace)'
                        : 'sk-...'
                    }
                  />
                  <Button
                    variant="default"
                    disabled={savingSecret || !aiApiKeyInput.trim()}
                    onClick={() => void handleSaveAiApiKey()}
                  >
                    <Lock className="h-3.5 w-3.5" />
                    Seal Key
                  </Button>
                </div>
              </FormField>

              {/* Model ID + Fetch Models */}
              <FormField
                label="Model ID (Searchable or Custom)"
                hint={
                  <button
                    type="button"
                    disabled={fetchingModels}
                    onClick={() => void handleFetchModels()}
                    className="inline-flex items-center gap-1 text-[#e5c354] hover:underline cursor-pointer disabled:opacity-50"
                  >
                    <RefreshCw
                      className={`h-3 w-3 ${fetchingModels ? 'animate-spin' : ''}`}
                    />
                    Fetch Models
                  </button>
                }
              >
                <Input
                  mono
                  value={draft.aiModel}
                  onChange={(e) => updateField('aiModel', e.target.value)}
                  placeholder="openai/gpt-4.1-mini or llama3.2:latest"
                />
              </FormField>

              {models.length > 0 && (
                <div className="flex flex-col gap-1.5 rounded-[8px] border border-[#27272a] bg-[#0c0c0e] p-2">
                  <Input
                    placeholder={`Filter ${models.length} fetched models...`}
                    value={modelSearch}
                    onChange={(e) => setModelSearch(e.target.value)}
                    className="h-7 text-[11.5px]"
                  />
                  <div className="max-h-32 overflow-y-auto">
                    {filteredModels.slice(0, 40).map((m) => (
                      <button
                        key={m}
                        type="button"
                        onClick={() => updateField('aiModel', m)}
                        className={`mono block w-full rounded px-2 py-1 text-left text-[11.5px] transition-colors cursor-pointer ${
                          draft.aiModel === m
                            ? 'bg-[#d4af37]/15 text-[#e5c354]'
                            : 'text-[#a1a1aa] hover:bg-[#1a1a1f] hover:text-[#fafafa]'
                        }`}
                      >
                        {m}
                      </button>
                    ))}
                  </div>
                </div>
              )}

              <div className="flex flex-wrap items-center justify-between gap-2 border-t border-[#1e1e22] pt-3">
                <span className="text-[11.5px] text-[#a1a1aa]">
                  {aiTestMsg ?? 'Test verifies endpoint reachability & auth.'}
                </span>
                <Button
                  size="sm"
                  variant="gold"
                  disabled={testingAi}
                  onClick={() => void handleTestAiConnection()}
                >
                  <RefreshCw className={`h-3 w-3 ${testingAi ? 'animate-spin' : ''}`} />
                  Test Connection
                </Button>
              </div>
            </CardContent>
          </Card>
        </div>
      )}

      {/* Tab 5.4: Data & Storage */}
      {activeTab === 'storage' && (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
          <Card>
            <CardHeader>
              <div>
                <CardTitle>Storage Mode &amp; Diagnostics</CardTitle>
                <CardDescription>
                  AppData per-user directory or Portable self-contained folder (via portable.flag).
                </CardDescription>
              </div>
              <Badge variant="gold">
                {storage.isPortable ? 'Portable Mode' : 'AppData Mode'}
              </Badge>
            </CardHeader>
            <CardContent className="flex flex-col gap-3 text-[12px]">
              <div className="flex items-center justify-between gap-2">
                <span className="text-[#71717a]">Active Data Path</span>
                <span className="mono truncate text-[#fafafa]" title={storage.dataDir}>
                  {storage.dataDir}
                </span>
              </div>
              <div className="flex items-center justify-between gap-2">
                <span className="text-[#71717a]">SQLite Ledger DB</span>
                <span className="mono truncate text-[#a1a1aa]" title={storage.dbPath}>
                  {storage.dbPath}
                </span>
              </div>
              <div className="flex items-center justify-between gap-2">
                <span className="text-[#71717a]">Rotating Logs Dir</span>
                <span className="mono truncate text-[#a1a1aa]" title={storage.logsDir}>
                  {storage.logsDir}
                </span>
              </div>
              <div className="flex items-center justify-between gap-2">
                <span className="text-[#71717a]">Database Size</span>
                <span className="mono text-[#fafafa]">
                  {formatBytes(storage.dbSizeBytes)}
                </span>
              </div>

              <div className="mt-2 flex flex-wrap gap-2">
                <Button
                  size="sm"
                  variant="gold"
                  disabled={savingSnapshot}
                  onClick={() => void handleSaveDebugSnapshot()}
                >
                  <Camera className="h-3.5 w-3.5" />
                  {savingSnapshot ? 'Saving...' : 'Save Debug Snapshot'}
                </Button>
                <Button size="sm" onClick={() => void handleOpenLogs()}>
                  <FolderOpen className="h-3.5 w-3.5" />
                  Open Logs Folder
                </Button>
              </div>
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <div>
                <CardTitle>
                  <Database className="h-4 w-4 text-[#d4af37]" />
                  <span>SQLite WAL &amp; Auto-Backups</span>
                </CardTitle>
                <CardDescription>
                  Forward-only migration guard with automatic pre-migration snapshots.
                </CardDescription>
              </div>
              <Badge variant="emerald" className="mono">
                {storage.journalMode} &middot; Schema v{storage.schemaVersion}
              </Badge>
            </CardHeader>
            <div className="overflow-x-auto">
              <table className="w-full border-collapse text-left">
                <thead>
                  <tr className="border-b border-[#27272a] bg-white/[0.015] text-[11px] font-semibold uppercase tracking-wider text-[#71717a]">
                    <th className="px-4 py-2.5">Backup File</th>
                    <th className="px-4 py-2.5">Size</th>
                    <th className="px-4 py-2.5">Created</th>
                    <th className="px-4 py-2.5 text-right">Action</th>
                  </tr>
                </thead>
                <tbody>
                  {storage.backups.map((b) => (
                    <tr
                      key={b.filename}
                      className="border-b border-[#1e1e22] text-[12px] last:border-none"
                    >
                      <td className="mono px-4 py-2.5 text-[#fafafa]">{b.filename}</td>
                      <td className="mono px-4 py-2.5 text-[#a1a1aa]">
                        {formatBytes(b.sizeBytes)}
                      </td>
                      <td className="px-4 py-2.5 text-[#71717a]">
                        {formatAge(b.createdMs)}
                      </td>
                      <td className="px-4 py-2.5 text-right">
                        <Button
                          size="sm"
                          variant="ghost"
                          disabled={verifyingBackup === b.filename}
                          onClick={() => void handleVerifyBackup(b.filename)}
                        >
                          {verifyingBackup === b.filename ? 'Checking...' : 'Verify'}
                        </Button>
                      </td>
                    </tr>
                  ))}
                  {storage.backups.length === 0 && (
                    <tr>
                      <td colSpan={4} className="px-4 py-8 text-center text-[#71717a]">
                        No SQLite backup snapshots created yet.
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
            </div>
          </Card>
        </div>
      )}
    </div>
  );
}
