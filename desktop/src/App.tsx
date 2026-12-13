import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  Activity,
  Crosshair,
  Eye,
  EyeOff,
  Keyboard,
  Play,
  Radio,
  Server,
  Square,
  Terminal,
  Wrench,
} from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Checkbox } from '@/components/ui/checkbox';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import { Spinner } from '@/components/ui/spinner';
import { useObsidianTheme } from './lib/theme';
import brandIcon from './assets/icon.jpg';
import type { BoxPreviewsPayload, DesktopConfig, RuntimeStatus, ScanReport } from './types';

type NavTab = 'ocr' | 'market' | 'calibration' | 'debug';
type BudgetCurrency = DesktopConfig['budget_currency'];

const BUDGET_PRESETS_BY_CURRENCY: Record<BudgetCurrency, number[]> = {
  exalt: [20, 50, 100, 500],
  chaos: [5, 20, 50, 100],
  divine: [1, 5, 20, 50],
};

const BUDGET_CURRENCY_META: Record<
  BudgetCurrency,
  { label: string; short: string; suffix: string; iconFile: string; fallbackColor: string; fallbackChar: string }
> = {
  exalt: {
    label: 'Exalted Orb',
    short: 'Ex',
    suffix: 'ex',
    iconFile: 'exalted_orb.png',
    fallbackColor: '#fbbf24',
    fallbackChar: 'E',
  },
  chaos: {
    label: 'Chaos Orb',
    short: 'Chaos',
    suffix: 'c',
    iconFile: 'chaos_orb.png',
    fallbackColor: '#38bdf8',
    fallbackChar: 'C',
  },
  divine: {
    label: 'Divine Orb',
    short: 'Div',
    suffix: 'd',
    iconFile: 'divine_orb.png',
    fallbackColor: '#e0b85c',
    fallbackChar: 'D',
  },
};

function CurrencyBadgeIcon({
  serverUrl,
  currency,
}: {
  serverUrl: string;
  currency: BudgetCurrency;
}) {
  const [broken, setBroken] = useState(false);
  const meta = BUDGET_CURRENCY_META[currency];
  const base = serverUrl.trim().replace(/\/+$/, '');
  if (base && !broken) {
    return (
      <img
        src={`${base}/icons/${meta.iconFile}`}
        alt={meta.short}
        onError={() => setBroken(true)}
        className="h-4 w-4 rounded-sm object-contain shrink-0"
      />
    );
  }
  return (
    <span
      style={{ color: meta.fallbackColor, borderColor: meta.fallbackColor }}
      className="inline-flex h-4 w-4 items-center justify-center rounded-full border text-[9px] font-bold shrink-0"
    >
      {meta.fallbackChar}
    </span>
  );
}

const STRATEGY_LABELS: Record<DesktopConfig['strategy'], string> = {
  fast_undercut: 'Fast Undercut (Queue #1)',
  match_top: 'Match Top Book',
  patient_wall: 'Patient Wall-Beat',
  instant_sweep: 'Instant Sweep',
};

const DEFAULT_CFG: DesktopConfig = {
  server_url: 'http://127.0.0.1:8080',
  league: 'Standard',
  strategy: 'fast_undercut',
  budget_div: 50,
  budget_currency: 'exalt',
  fallback_quote: 'exalt',
  auto_skip_thin_walls: true,
  keep_ocr_running: false,
  scan_interval_ms: 450,
  minimize_to_tray: true,
  push_live_enabled: false,
  push_token: '',
  alt_box: { x: 686, y: 203, w: 312, h: 597 },
  want_box: { x: 346, y: 275, w: 312, h: 95 },
  have_box: { x: 1021, y: 279, w: 306, h: 90 },
  models_dir: '',
};

export function App() {
  const [theme, setTheme] = useObsidianTheme();
  const [tab, setTab] = useState<NavTab>('ocr');
  const [cfg, setCfg] = useState<DesktopConfig>(DEFAULT_CFG);
  const [leagues, setLeagues] = useState<string[]>(['Standard']);
  const [status, setStatus] = useState<RuntimeStatus>({
    running: false,
    show_boxes: false,
    models_ready: false,
    models_dir: null,
    models_error: null,
  });
  const [serverMsg, setServerMsg] = useState<string>('Checking Python engine...');
  const [serverOk, setServerOk] = useState<boolean>(false);
  const [logs, setLogs] = useState<ScanReport[]>([]);
  const [saveToast, setSaveToast] = useState<string | null>(null);
  const [scanningNow, setScanningNow] = useState<boolean>(false);
  const [calDelaySec, setCalDelaySec] = useState<number>(3);
  const [calibratingTarget, setCalibratingTarget] = useState<string | null>(null);
  const [previews, setPreviews] = useState<BoxPreviewsPayload | null>(null);
  const [previewBusy, setPreviewBusy] = useState<boolean>(false);

  const loadPreviews = async () => {
    setPreviewBusy(true);
    try {
      const res = await invoke<BoxPreviewsPayload>('capture_box_previews');
      setPreviews(res);
    } catch {
      // ignore preview errors
    } finally {
      setPreviewBusy(false);
    }
  };

  const loadLeagues = async (url: string, currentLeague?: string) => {
    try {
      const res = await invoke<{ leagues?: string[]; default_league?: string }>('get_leagues', {
        serverUrl: url,
      });
      const list = res?.leagues?.length ? res.leagues : ['Standard'];
      const active = currentLeague || res?.default_league || list[0] || 'Standard';
      setLeagues(list.includes(active) ? list : [active, ...list]);
    } catch {
      // keep fallback list when server is offline
    }
  };

  useEffect(() => {
    invoke<DesktopConfig>('get_config')
      .then((c) => {
        setCfg(c);
        void handlePing(c.server_url);
        void loadLeagues(c.server_url, c.league);
      })
      .catch(() => {});

    invoke<RuntimeStatus>('get_runtime_status')
      .then(setStatus)
      .catch(() => {});

    const unlistenStatus = listen<RuntimeStatus>('runtime-status', (e) => {
      setStatus(e.payload);
    });
    const unlistenScan = listen<ScanReport>('ocr-scan-result', (e) => {
      if (e.payload.status === 'WAITING_ALT') return;
      setLogs((prev) => [e.payload, ...prev].slice(0, 40));
    });
    const unlistenCfg = listen<DesktopConfig>('config-updated', (e) => {
      setCfg(e.payload);
      setCalibratingTarget(null);
      setSaveToast('Box Saved');
      window.setTimeout(() => setSaveToast(null), 1500);
      void loadPreviews();
    });

    return () => {
      void unlistenStatus.then((f) => f());
      void unlistenScan.then((f) => f());
      void unlistenCfg.then((f) => f());
    };
  }, []);

  const handlePing = async (url: string) => {
    try {
      const res = await invoke<{ identity?: { name?: string; ip?: string }; version?: string }>(
        'ping_server',
        { serverUrl: url },
      );
      const name = res?.identity?.name || 'Trader';
      const ip = res?.identity?.ip ? ` (${res.identity.ip})` : '';
      setServerOk(true);
      setServerMsg(`Connected • ${name}${ip} • v${res?.version || '0.6.9'}`);
    } catch (err) {
      setServerOk(false);
      setServerMsg(err instanceof Error ? err.message : String(err));
    }
  };

  const handleSave = async (next: DesktopConfig) => {
    setCfg(next);
    try {
      const saved = await invoke<DesktopConfig>('save_desktop_config', { cfg: next });
      setCfg(saved);
      const rt = await invoke<RuntimeStatus>('get_runtime_status');
      setStatus(rt);
      setSaveToast('Saved');
      window.setTimeout(() => setSaveToast(null), 1500);
    } catch (err) {
      setSaveToast(err instanceof Error ? err.message : String(err));
    }
  };

  const toggleRunning = async () => {
    const rt = await invoke<RuntimeStatus>('set_overlay_running', {
      running: !status.running,
    });
    setStatus(rt);
  };

  const toggleBoxes = async () => {
    const rt = await invoke<RuntimeStatus>('set_show_boxes', {
      show: !status.show_boxes,
    });
    setStatus(rt);
  };

  const runTestScan = async () => {
    setScanningNow(true);
    try {
      const rep = await invoke<ScanReport>('trigger_test_scan');
      setLogs((prev) => [rep, ...prev].slice(0, 40));
    } finally {
      setScanningNow(false);
    }
  };

  const compactUrl = `${cfg.server_url.trim().replace(/\/+$/, '')}/?compact=1&theme=${theme}&league=${encodeURIComponent(cfg.league || 'Standard')}`;
  const latestReport = logs[0] ?? null;

  return (
    <div className="flex h-screen w-screen overflow-hidden text-[var(--text-primary)]">
      {/* Left Obsidian Sidebar */}
      <aside className="w-72 shrink-0 border-r-[3px] border-[var(--obsidian-rim)] bg-[rgba(10,11,15,0.96)] flex flex-col justify-between p-4">
        <div className="space-y-4 overflow-y-auto pr-0.5">
          {/* Brand + Engine Status */}
          <Card gem="alt">
            <CardContent className="p-4 space-y-3">
              <div className="flex items-center gap-3">
                <div
                  title="Hideout Warrior"
                  className="grid h-10 w-10 shrink-0 place-items-center overflow-hidden rounded-[8px] border-[1.5px] border-[var(--obsidian-edge)] bg-[#090a0e] shadow-[inset_0_1px_0_rgba(255,255,255,0.14)]"
                >
                  <img
                    src={brandIcon}
                    alt="Hideout Warrior"
                    className="h-9 w-9 object-contain grayscale brightness-125 contrast-125 mix-blend-lighten"
                  />
                </div>
                <div className="min-w-0">
                  <h1 className="font-display text-sm font-semibold tracking-wider text-[var(--silver-bright)] truncate">
                    HIDEOUT WARRIOR
                  </h1>
                  <p className="text-xs text-[var(--text-secondary)]">Rust ONNX + Python</p>
                </div>
              </div>
              <Badge variant={status.models_ready ? 'success' : 'destructive'}>
                {status.models_ready ? 'ONNX Engine Ready' : 'ONNX Missing'}
              </Badge>
            </CardContent>
          </Card>

          {/* Compact Theme Switcher */}
          <div
            role="group"
            aria-label="Theme switcher"
            className="obsidian-recess grid grid-cols-2 gap-1 p-1"
          >
            <button
              type="button"
              onClick={() => setTheme('gold')}
              className={`inline-flex items-center justify-center gap-1.5 rounded-[5px] border py-1.5 text-xs font-semibold cursor-pointer transition-all ${
                theme === 'gold'
                  ? 'border-[var(--accent-dim)] bg-[var(--obsidian-hover)] text-[var(--silver-bright)]'
                  : 'border-transparent text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
              }`}
            >
              <span className="h-2 w-2 rounded-full bg-[#f5d88c]" />
              Gold
            </button>
            <button
              type="button"
              onClick={() => setTheme('arcane')}
              className={`inline-flex items-center justify-center gap-1.5 rounded-[5px] border py-1.5 text-xs font-semibold cursor-pointer transition-all ${
                theme === 'arcane'
                  ? 'border-[var(--accent-dim)] bg-[var(--obsidian-hover)] text-[var(--silver-bright)]'
                  : 'border-transparent text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
              }`}
            >
              <span
                className="h-2 w-2 rounded-full"
                style={{ background: 'linear-gradient(135deg, #60a5fa, #c084fc)' }}
              />
              Arcane
            </button>
          </div>

          {/* Navigation */}
          <nav className="space-y-2">
            {(
              [
                ['ocr', 'OCR & Overlay', Activity],
                ['market', 'Market Desk', Server],
                ['calibration', 'Calibration', Crosshair],
                ['debug', 'Debug Log', Terminal],
              ] as const
            ).map(([key, label, Icon]) => (
              <Button
                key={key}
                type="button"
                variant={tab === key ? 'primary' : 'secondary'}
                onClick={() => setTab(key)}
                className="w-full justify-start gap-2.5"
              >
                <Icon className="h-4 w-4 shrink-0" />
                <span>{label}</span>
              </Button>
            ))}
          </nav>

          {/* Hotkeys Legend */}
          <Card gem="none">
            <CardHeader className="px-4 pt-3.5 pb-2">
              <CardTitle className="text-xs text-[var(--accent-bright)] flex items-center gap-1.5">
                <Keyboard className="h-3.5 w-3.5 shrink-0" /> Hotkeys
              </CardTitle>
            </CardHeader>
            <CardContent className="px-4 py-3 space-y-2 text-xs text-[var(--text-secondary)]">
              <div className="flex justify-between items-center">
                <span>Toggle Overlay</span>
                <Badge variant="outline" className="font-mono">
                  F9
                </Badge>
              </div>
              <div className="flex justify-between items-center">
                <span>Show/Hide Boxes</span>
                <Badge variant="outline" className="font-mono">
                  F10
                </Badge>
              </div>
              <div className="flex justify-between items-center">
                <span>Test Single Scan</span>
                <Badge variant="outline" className="font-mono">
                  F8
                </Badge>
              </div>
            </CardContent>
          </Card>
        </div>

        {/* Bottom Primary Overlay Controls */}
        <div className="space-y-2.5 pt-4 border-t border-[var(--obsidian-rim)]">
          <Button
            type="button"
            variant={status.running ? 'destructive' : 'primary'}
            onClick={() => void toggleRunning()}
            className="w-full"
          >
            {status.running ? (
              <>
                <Square className="h-3.5 w-3.5" /> Stop Overlay (F9)
              </>
            ) : (
              <>
                <Play className="h-3.5 w-3.5" /> Start Overlay (F9)
              </>
            )}
          </Button>

          <div className="grid grid-cols-2 gap-2.5">
            <Button
              type="button"
              size="sm"
              variant="default"
              onClick={() => void toggleBoxes()}
              className="h-8"
            >
              {status.show_boxes ? <EyeOff className="h-3.5 w-3.5" /> : <Eye className="h-3.5 w-3.5" />}
              Boxes
            </Button>
            <Button
              type="button"
              size="sm"
              variant="default"
              disabled={scanningNow}
              onClick={() => void runTestScan()}
              className="h-8"
            >
              {scanningNow ? <Spinner className="h-3.5 w-3.5" /> : <Wrench className="h-3.5 w-3.5" />}
              Scan
            </Button>
          </div>
        </div>
      </aside>

      {/* Main Content */}
      <main className="flex-1 overflow-y-auto p-6 space-y-5">
        {tab === 'ocr' && (
          <div className="space-y-5 max-w-4xl">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <h2 className="font-display text-base text-[var(--accent-bright)]">
                Desktop OCR &amp; Overlay Engine
              </h2>
              {saveToast && <Badge variant="success">{saveToast}</Badge>}
            </div>

            {status.models_error && (
              <div className="rounded-[8px] border border-[var(--red-border)] bg-red-950/40 p-3.5 text-xs text-[var(--red)]">
                <strong>ONNX Model Error:</strong> {status.models_error}
              </div>
            )}

            {/* Python Server Connection */}
            <Card>
              <CardHeader className="flex-row items-center justify-between gap-3 flex-wrap space-y-0">
                <CardTitle>Python Engine Server</CardTitle>
                <Badge variant={serverOk ? 'success' : 'destructive'}>{serverMsg}</Badge>
              </CardHeader>
              <CardContent className="flex flex-wrap items-center gap-3">
                <Input
                  value={cfg.server_url}
                  onChange={(e) => setCfg({ ...cfg, server_url: e.target.value })}
                  placeholder="http://127.0.0.1:8080"
                  className="flex-1 min-w-56 font-mono"
                />
                <Button
                  type="button"
                  variant="primary"
                  onClick={() => {
                    void handleSave(cfg);
                    void handlePing(cfg.server_url);
                    void loadLeagues(cfg.server_url, cfg.league);
                  }}
                >
                  Save &amp; Ping
                </Button>
              </CardContent>
            </Card>

            {/* Strategy & Budget */}
            <Card gem="alt">
              <CardContent className="grid grid-cols-1 md:grid-cols-2 gap-5">
                <div className="space-y-1.5">
                  <Label htmlFor="desk-league">League</Label>
                  <Select
                    value={cfg.league || 'Standard'}
                    onValueChange={(v) =>
                      void handleSave({
                        ...cfg,
                        league: v,
                      })
                    }
                  >
                    <SelectTrigger id="desk-league">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      {leagues.map((lg) => (
                        <SelectItem key={lg} value={lg}>
                          {lg}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>

                <div className="space-y-1.5">
                  <Label htmlFor="desk-strategy">Flip Strategy</Label>
                  <Select
                    value={cfg.strategy}
                    onValueChange={(v) =>
                      void handleSave({
                        ...cfg,
                        strategy: v as DesktopConfig['strategy'],
                      })
                    }
                  >
                    <SelectTrigger id="desk-strategy">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      {(Object.keys(STRATEGY_LABELS) as DesktopConfig['strategy'][]).map((k) => (
                        <SelectItem key={k} value={k}>
                          {STRATEGY_LABELS[k]}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>

                <div className="space-y-1.5 md:col-span-2">
                  <Label htmlFor="desk-budget">Your Budget</Label>
                  <div className="flex flex-wrap items-center gap-2">
                    <Select
                      value={cfg.budget_currency || 'exalt'}
                      onValueChange={(v) => {
                        const nextCur = v as BudgetCurrency;
                        const preset = BUDGET_PRESETS_BY_CURRENCY[nextCur][1];
                        void handleSave({
                          ...cfg,
                          budget_currency: nextCur,
                          budget_div: preset,
                        });
                      }}
                    >
                      <SelectTrigger aria-label="Budget Currency" className="w-40">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        {(['exalt', 'chaos', 'divine'] as BudgetCurrency[]).map((cur) => (
                          <SelectItem key={cur} value={cur}>
                            <span className="inline-flex items-center gap-2">
                              <CurrencyBadgeIcon serverUrl={cfg.server_url} currency={cur} />
                              <span>{BUDGET_CURRENCY_META[cur].label}</span>
                            </span>
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>

                    <Input
                      id="desk-budget"
                      type="number"
                      min="1"
                      step="1"
                      value={cfg.budget_div}
                      onChange={(e) =>
                        void handleSave({
                          ...cfg,
                          budget_div: Math.max(1, Number(e.target.value) || 50),
                        })
                      }
                      className="w-24 font-mono"
                    />

                    <div
                      role="group"
                      aria-label="Budget presets"
                      className="obsidian-recess inline-flex h-9 overflow-hidden"
                    >
                      {BUDGET_PRESETS_BY_CURRENCY[cfg.budget_currency || 'exalt'].map((preset) => {
                        const cur = cfg.budget_currency || 'exalt';
                        const active = Math.round(cfg.budget_div) === preset;
                        return (
                          <button
                            key={preset}
                            type="button"
                            onClick={() => void handleSave({ ...cfg, budget_div: preset })}
                            style={active ? { background: 'var(--seg-active-bg)' } : undefined}
                            className={`border-r last:border-r-0 border-[var(--obsidian-rim)] px-2.5 font-mono text-xs cursor-pointer transition-colors ${
                              active
                                ? 'font-semibold text-white'
                                : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-white/5'
                            }`}
                          >
                            {preset}
                            {BUDGET_CURRENCY_META[cur].suffix}
                          </button>
                        );
                      })}
                    </div>
                  </div>
                </div>

                <div className="space-y-1.5">
                  <Label htmlFor="desk-interval">Scan Interval (ms)</Label>
                  <Input
                    id="desk-interval"
                    type="number"
                    min="150"
                    max="5000"
                    step="50"
                    value={cfg.scan_interval_ms}
                    onChange={(e) =>
                      void handleSave({
                        ...cfg,
                        scan_interval_ms: Math.max(150, Number(e.target.value) || 450),
                      })
                    }
                    className="font-mono"
                  />
                </div>

                <div className="space-y-1.5">
                  <Label htmlFor="desk-models">ONNX Models Folder (optional)</Label>
                  <Input
                    id="desk-models"
                    value={cfg.models_dir}
                    onChange={(e) => setCfg({ ...cfg, models_dir: e.target.value })}
                    onBlur={() => void handleSave(cfg)}
                    placeholder={status.models_dir || 'Auto-detected'}
                    className="font-mono"
                  />
                </div>
              </CardContent>
            </Card>

            {/* QoL Toggles */}
            <Card gem="none">
              <CardContent className="grid grid-cols-1 sm:grid-cols-2 gap-4">
                <div className="flex items-center gap-3">
                  <Checkbox
                    id="dchk-thin"
                    checked={cfg.auto_skip_thin_walls}
                    onCheckedChange={(v) =>
                      void handleSave({ ...cfg, auto_skip_thin_walls: v === true })
                    }
                  />
                  <Label htmlFor="dchk-thin" className="cursor-pointer normal-case text-xs">
                    Auto-skip thin dust walls
                  </Label>
                </div>

                <div className="flex items-center gap-3">
                  <Checkbox
                    id="dchk-keep"
                    checked={cfg.keep_ocr_running}
                    onCheckedChange={(v) =>
                      void handleSave({ ...cfg, keep_ocr_running: v === true })
                    }
                  />
                  <Label htmlFor="dchk-keep" className="cursor-pointer normal-case text-xs">
                    Keep OCR running (no Alt hold)
                  </Label>
                </div>

                <div className="flex items-center gap-3">
                  <Checkbox
                    id="dchk-push"
                    checked={cfg.push_live_enabled}
                    onCheckedChange={(v) =>
                      void handleSave({ ...cfg, push_live_enabled: v === true })
                    }
                  />
                  <Label
                    htmlFor="dchk-push"
                    className="inline-flex items-center gap-1.5 cursor-pointer normal-case text-xs"
                  >
                    <Radio className="h-3.5 w-3.5 text-[var(--green)]" /> Push live OCR to Team Desk
                  </Label>
                </div>

                <div className="flex items-center gap-3">
                  <Checkbox
                    id="dchk-tray"
                    checked={cfg.minimize_to_tray}
                    onCheckedChange={(v) =>
                      void handleSave({ ...cfg, minimize_to_tray: v === true })
                    }
                  />
                  <Label htmlFor="dchk-tray" className="cursor-pointer normal-case text-xs">
                    Minimize to System Tray on close
                  </Label>
                </div>
              </CardContent>
            </Card>

            {/* Latest Live Result Summary */}
            {latestReport && (
              <Card>
                <CardHeader className="flex-row items-center justify-between space-y-0">
                  <CardTitle>Latest OCR Result</CardTitle>
                  <Badge variant="secondary" className="font-mono">
                    {latestReport.status} &bull; {latestReport.ocr_ms.toFixed(1)} ms
                  </Badge>
                </CardHeader>
                <CardContent className="space-y-3 text-xs">
                  <div className="text-[var(--text-secondary)]">
                    Pair: <strong className="text-[var(--text-primary)]">{latestReport.want_name || '?'}</strong> &harr;{' '}
                    <strong className="text-[var(--text-primary)]">{latestReport.have_name || '?'}</strong> &bull; Tiers: Avail{' '}
                    {latestReport.available_count} / Comp {latestReport.competing_count}
                  </div>
                  {latestReport.plan_response?.plan && (
                    <div className="obsidian-recess p-3.5 space-y-1 text-[var(--text-primary)]">
                      <div className="font-bold text-[var(--green)]">
                        {latestReport.plan_response.plan.verdict} &mdash;{' '}
                        {latestReport.plan_response.plan.verdict_reason}
                      </div>
                      {latestReport.plan_response.plan.step0_text && (
                        <div className="text-sky-300">
                          &bull; 0. {latestReport.plan_response.plan.step0_text}
                        </div>
                      )}
                      <div>&bull; 1. {latestReport.plan_response.plan.step1_text}</div>
                      <div>&bull; 2. {latestReport.plan_response.plan.step2_text}</div>
                      {latestReport.plan_response.plan.alt_hop_text && (
                        <div className="text-sky-300">
                          &bull; {latestReport.plan_response.plan.alt_hop_text}
                        </div>
                      )}
                    </div>
                  )}
                </CardContent>
              </Card>
            )}
          </div>
        )}

        {tab === 'market' && (
          <div className="h-[calc(100vh-3rem)] flex flex-col gap-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className="font-display text-base text-[var(--accent-bright)]">
                Market Desk (Compact &mdash; {cfg.server_url})
              </h2>
              <Badge variant="outline">Opportunities &bull; Live Coverage &bull; Manual Book</Badge>
            </div>
            <Card gem="none" className="flex-1 overflow-hidden">
              <CardContent className="p-0 h-full">
                <iframe
                  src={compactUrl}
                  title="Hideout Warrior Market Desk"
                  className="w-full h-full border-0 bg-[var(--bg-base)]"
                />
              </CardContent>
            </Card>
          </div>
        )}

        {tab === 'calibration' && (
          <div className="space-y-5 max-w-3xl">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h2 className="font-display text-base text-[var(--accent-bright)]">
                  Capture Coordinates (Physical Pixels)
                </h2>
                <p className="text-xs text-[var(--text-secondary)] mt-0.5">
                  Set delay, click Draw Box, switch to PoE 2 &amp; hold Alt before screen freezes.
                </p>
              </div>
              <div className="flex items-center gap-2.5">
                <div className="flex items-center gap-2">
                  <Label htmlFor="cal-delay">Delay (sec)</Label>
                  <Input
                    id="cal-delay"
                    type="number"
                    min={0}
                    max={10}
                    value={calDelaySec}
                    onChange={(e) =>
                      setCalDelaySec(Math.max(0, Math.min(10, Number(e.target.value) || 0)))
                    }
                    className="w-20 font-mono"
                  />
                </div>
                <Button
                  type="button"
                  size="sm"
                  disabled={previewBusy}
                  onClick={() => void loadPreviews()}
                >
                  {previewBusy ? <Spinner className="h-3.5 w-3.5" /> : <Eye className="h-3.5 w-3.5" />}
                  Preview Crops
                </Button>
                <Button type="button" size="sm" onClick={() => void toggleBoxes()}>
                  {status.show_boxes ? 'Hide Boxes (F10)' : 'Show Boxes (F10)'}
                </Button>
              </div>
            </div>

            {previews && (
              <Card gem="alt">
                <CardHeader className="flex-row items-center justify-between space-y-0">
                  <CardTitle>Live Box Crop Previews</CardTitle>
                  {previews.is_black ? (
                    <Badge variant="destructive">Black Frame — Switch PoE 2 to Windowed Fullscreen</Badge>
                  ) : (
                    <Badge variant="success">Capture Active</Badge>
                  )}
                </CardHeader>
                <CardContent className="grid grid-cols-1 md:grid-cols-3 gap-4 text-xs">
                  <div className="obsidian-recess p-3 space-y-2">
                    <div className="font-semibold text-[var(--accent-bright)]">ALT Box</div>
                    {previews.alt_url ? (
                      <img src={previews.alt_url} alt="ALT crop" className="w-full max-h-40 object-contain rounded" />
                    ) : (
                      <div className="text-[var(--text-muted)]">No image</div>
                    )}
                  </div>
                  <div className="obsidian-recess p-3 space-y-2">
                    <div className="flex items-center justify-between gap-2">
                      <span className="font-semibold text-[var(--green)]">I WANT</span>
                      <span className="font-mono text-[var(--text-primary)] truncate">
                        {previews.want_text || '—'}
                      </span>
                    </div>
                    {previews.want_url ? (
                      <img src={previews.want_url} alt="I WANT crop" className="w-full max-h-24 object-contain rounded" />
                    ) : (
                      <div className="text-[var(--text-muted)]">No image</div>
                    )}
                  </div>
                  <div className="obsidian-recess p-3 space-y-2">
                    <div className="flex items-center justify-between gap-2">
                      <span className="font-semibold text-sky-400">I HAVE</span>
                      <span className="font-mono text-[var(--text-primary)] truncate">
                        {previews.have_text || '—'}
                      </span>
                    </div>
                    {previews.have_url ? (
                      <img src={previews.have_url} alt="I HAVE crop" className="w-full max-h-24 object-contain rounded" />
                    ) : (
                      <div className="text-[var(--text-muted)]">No image</div>
                    )}
                  </div>
                </CardContent>
              </Card>
            )}

            {(
              [
                ['alt_box', 'ALT Market Ratio Box (Available + Competing Trades)'],
                ['want_box', 'I WANT Currency Label Box'],
                ['have_box', 'I HAVE Currency Label Box'],
              ] as const
            ).map(([field, title]) => {
              const r = cfg[field];
              const isBusy = calibratingTarget === field;
              return (
                <Card key={field}>
                  <CardHeader className="flex-row items-center justify-between gap-2 space-y-0">
                    <CardTitle>{title}</CardTitle>
                    <Button
                      type="button"
                      size="sm"
                      variant="primary"
                      disabled={calibratingTarget !== null}
                      onClick={() => {
                        setCalibratingTarget(field);
                        void invoke('start_box_calibration', {
                          target: field,
                          delaySec: calDelaySec,
                        }).catch((err) => {
                          setCalibratingTarget(null);
                          setSaveToast(err instanceof Error ? err.message : String(err));
                        });
                      }}
                    >
                      <Crosshair className="h-3.5 w-3.5" />
                      {isBusy ? 'Calibrating...' : 'Draw Box'}
                    </Button>
                  </CardHeader>
                  <CardContent className="grid grid-cols-4 gap-4">
                    {(['x', 'y', 'w', 'h'] as const).map((dim) => (
                      <div key={dim} className="space-y-1.5">
                        <Label htmlFor={`${field}-${dim}`}>{dim}</Label>
                        <Input
                          id={`${field}-${dim}`}
                          type="number"
                          value={r[dim]}
                          onChange={(e) => {
                            const updated = {
                              ...cfg,
                              [field]: { ...r, [dim]: Number(e.target.value) || 0 },
                            };
                            void handleSave(updated);
                          }}
                          className="font-mono"
                        />
                      </div>
                    ))}
                  </CardContent>
                </Card>
              );
            })}
          </div>
        )}

        {tab === 'debug' && (
          <div className="space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <h2 className="font-display text-base text-[var(--accent-bright)]">
                Rust ONNX OCR Debug Log
              </h2>
              <div className="flex gap-2.5">
                <Button type="button" size="sm" variant="primary" onClick={() => void runTestScan()}>
                  Run Test Scan (F8)
                </Button>
                <Button type="button" size="sm" variant="outline" onClick={() => setLogs([])}>
                  Clear
                </Button>
              </div>
            </div>

            {logs.length === 0 ? (
              <Card gem="none">
                <CardContent className="p-8 text-center text-xs text-[var(--text-secondary)]">
                  No OCR scans yet. Click <strong>Run Test Scan (F8)</strong> or start Overlay and hold Alt in PoE 2.
                </CardContent>
              </Card>
            ) : (
              <div className="space-y-3">
                {logs.map((rep, idx) => (
                  <Card key={`${rep.timestamp_ms}-${idx}`} gem="none">
                    <CardContent className="p-4 space-y-1.5 font-mono text-xs">
                      <div className="flex flex-wrap justify-between gap-2 text-[var(--accent-bright)]">
                        <span>
                          [{new Date(rep.timestamp_ms).toLocaleTimeString()}] Status: {rep.status} | AltHeld:{' '}
                          {rep.alt_held ? 'YES' : 'NO'}
                        </span>
                        <span>
                          Time: {rep.ocr_ms.toFixed(1)} ms | Boxes: {rep.raw_boxes.length}
                        </span>
                      </div>
                      <div className="text-[var(--text-primary)]">
                        WANT: &apos;{rep.want_name}&apos; | HAVE: &apos;{rep.have_name}&apos; | Tiers: A=
                        {rep.available_count}, C={rep.competing_count}
                      </div>
                      {rep.error && <div className="text-[var(--red)]">Error: {rep.error}</div>}
                      {rep.raw_boxes.length > 0 && (
                        <div className="text-[var(--text-secondary)] break-all">
                          Raw: {rep.raw_boxes.map((b) => `[${b.confidence.toFixed(2)}] '${b.text}'`).join(' | ')}
                        </div>
                      )}
                    </CardContent>
                  </Card>
                ))}
              </div>
            )}
          </div>
        )}
      </main>
    </div>
  );
}
