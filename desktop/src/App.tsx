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
import { Avatar, AvatarFallback } from '@/components/ui/8bit/avatar';
import { Badge } from '@/components/ui/8bit/badge';
import { Button } from '@/components/ui/8bit/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/8bit/card';
import { Checkbox } from '@/components/ui/8bit/checkbox';
import { Input } from '@/components/ui/8bit/input';
import { Label } from '@/components/ui/8bit/label';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/8bit/select';
import { Spinner } from '@/components/ui/8bit/spinner';
import type { DesktopConfig, RuntimeStatus, ScanReport } from './types';

type NavTab = 'ocr' | 'market' | 'calibration' | 'debug';

const STRATEGY_LABELS: Record<DesktopConfig['strategy'], string> = {
  fast_undercut: 'Fast Undercut (Queue #1)',
  match_top: 'Match Top Book',
  patient_wall: 'Patient Wall-Beat',
  instant_sweep: 'Instant Sweep',
};

const DEFAULT_CFG: DesktopConfig = {
  server_url: 'http://127.0.0.1:8080',
  strategy: 'fast_undercut',
  budget_div: 50,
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
  const [tab, setTab] = useState<NavTab>('ocr');
  const [cfg, setCfg] = useState<DesktopConfig>(DEFAULT_CFG);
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

  useEffect(() => {
    invoke<DesktopConfig>('get_config')
      .then((c) => {
        setCfg(c);
        void handlePing(c.server_url);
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
      setServerMsg(`Connected • ${name}${ip} • v${res?.version || '0.6.4'}`);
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

  const compactUrl = `${cfg.server_url.trim().replace(/\/+$/, '')}/?compact=1`;
  const latestReport = logs[0] ?? null;

  return (
    <div className="flex h-screen w-screen overflow-hidden text-[10px] leading-relaxed">
      {/* Left 8bit Sidebar */}
      <aside className="w-68 shrink-0 border-r-4 border-[#6e552c] bg-[#120e0a] flex flex-col justify-between p-4">
        <div className="space-y-5">
          <Card font="normal" className="mx-1.5">
            <CardContent font="normal" className="p-3.5 space-y-3">
              <div className="flex items-center gap-3">
                <Avatar font="normal" className="size-9 shrink-0">
                  <AvatarFallback className="bg-[#332512] text-[#f4d78b] text-xs font-bold">
                    HW
                  </AvatarFallback>
                </Avatar>
                <div className="min-w-0">
                  <h1 className="retro text-[10px] leading-snug text-[#f4d78b]">
                    HIDEOUT WARRIOR
                  </h1>
                  <p className="text-[11px] text-[#9c8d77] mt-1">
                    Rust ONNX + Python
                  </p>
                </div>
              </div>
              <div>
                <Badge
                  font="normal"
                  variant={status.models_ready ? 'default' : 'destructive'}
                  className={
                    status.models_ready
                      ? 'bg-emerald-800 border-emerald-700 text-emerald-100 text-[10px]'
                      : 'text-[10px]'
                  }
                >
                  {status.models_ready ? 'ONNX Engine Ready' : 'ONNX Missing'}
                </Badge>
              </div>
            </CardContent>
          </Card>

          <nav className="space-y-3 px-1.5">
            {([
              ['ocr', 'OCR & Overlay', Activity],
              ['market', 'Market Desk', Server],
              ['calibration', 'Calibration', Crosshair],
              ['debug', 'Debug Log', Terminal],
            ] as const).map(([key, label, Icon]) => (
              <Button
                key={key}
                type="button"
                font="normal"
                size="sm"
                variant={tab === key ? 'default' : 'secondary'}
                onClick={() => setTab(key)}
                className="w-full justify-start gap-2.5"
              >
                <Icon className="h-4 w-4 shrink-0" />
                <span>{label}</span>
              </Button>
            ))}
          </nav>

          {/* Hotkeys Legend */}
          <Card font="normal" className="mx-1.5">
            <CardHeader font="retro" className="pb-1 pt-3 px-3.5">
              <CardTitle font="retro" className="text-[10px] text-[#e3c47a] flex items-center gap-1.5">
                <Keyboard className="h-3.5 w-3.5 shrink-0" /> Hotkeys
              </CardTitle>
            </CardHeader>
            <CardContent font="normal" className="px-3.5 pb-3 pt-1 space-y-2 text-[11px] text-[#c7b89e]">
              <div className="flex justify-between items-center">
                <span>Toggle Overlay</span>
                <Badge font="normal" variant="outline" className="font-mono text-[10px]">
                  F9
                </Badge>
              </div>
              <div className="flex justify-between items-center">
                <span>Show/Hide Boxes</span>
                <Badge font="normal" variant="outline" className="font-mono text-[10px]">
                  F10
                </Badge>
              </div>
              <div className="flex justify-between items-center">
                <span>Test Single Scan</span>
                <Badge font="normal" variant="outline" className="font-mono text-[10px]">
                  F8
                </Badge>
              </div>
            </CardContent>
          </Card>
        </div>

        {/* Bottom Primary Overlay Controls */}
        <div className="space-y-3 pt-4 border-t-2 border-[#4a3922] px-1.5">
          <Button
            type="button"
            font="normal"
            variant={status.running ? 'destructive' : 'default'}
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

          <div className="grid grid-cols-2 gap-3">
            <Button
              type="button"
              font="normal"
              size="sm"
              variant="outline"
              onClick={() => void toggleBoxes()}
            >
              {status.show_boxes ? <EyeOff className="h-3.5 w-3.5" /> : <Eye className="h-3.5 w-3.5" />}
              Boxes
            </Button>
            <Button
              type="button"
              font="normal"
              size="sm"
              variant="outline"
              disabled={scanningNow}
              onClick={() => void runTestScan()}
            >
              {scanningNow ? (
                <Spinner variant="diamond" className="size-3.5" />
              ) : (
                <Wrench className="h-3.5 w-3.5" />
              )}
              Scan
            </Button>
          </div>
        </div>
      </aside>

      {/* Main Content */}
      <main className="flex-1 overflow-y-auto p-6 space-y-6">
        {tab === 'ocr' && (
          <div className="space-y-6 max-w-4xl">
            <div className="flex flex-wrap items-center justify-between gap-3 px-1.5">
              <h2 className="retro text-xs text-[#f4d78b]">
                Desktop OCR &amp; Overlay Engine (Mode A)
              </h2>
              {saveToast && (
                <Badge
                  font="normal"
                  className="bg-emerald-800 border-emerald-700 text-emerald-100 text-[11px]"
                >
                  {saveToast}
                </Badge>
              )}
            </div>

            {status.models_error && (
              <div className="mx-1.5 rounded border-2 border-[#f87171]/60 bg-[#2a1010] p-3 text-[#f87171]">
                <strong>ONNX Model Error:</strong> {status.models_error}
              </div>
            )}

            {/* Python Server Connection */}
            <Card font="normal" className="mx-1.5">
              <CardHeader font="retro" className="flex flex-row items-center justify-between gap-3 flex-wrap pb-2">
                <CardTitle font="retro" className="text-[11px] text-[#e3c47a]">
                  Python Engine Server
                </CardTitle>
                <Badge
                  font="normal"
                  variant={serverOk ? 'default' : 'destructive'}
                  className={
                    serverOk
                      ? 'bg-emerald-800 border-emerald-700 text-emerald-100 text-[11px]'
                      : 'text-[11px]'
                  }
                >
                  {serverMsg}
                </Badge>
              </CardHeader>
              <CardContent font="normal" className="flex flex-wrap items-center gap-3 pt-1">
                <Input
                  font="normal"
                  value={cfg.server_url}
                  onChange={(e) => setCfg({ ...cfg, server_url: e.target.value })}
                  placeholder="http://127.0.0.1:8080"
                  className="flex-1 min-w-56 font-mono text-xs"
                />
                <Button
                  type="button"
                  font="normal"
                  size="sm"
                  onClick={() => {
                    void handleSave(cfg);
                    void handlePing(cfg.server_url);
                  }}
                >
                  Save &amp; Ping
                </Button>
              </CardContent>
            </Card>

            {/* Strategy & Budget */}
            <Card font="normal" className="mx-1.5">
              <CardContent font="normal" className="p-5 grid grid-cols-1 md:grid-cols-2 gap-5">
                <div className="space-y-2">
                  <Label font="normal" htmlFor="desk-strategy" className="text-xs text-[#9c8d77]">
                    Flip Strategy
                  </Label>
                  <Select
                    value={cfg.strategy}
                    onValueChange={(v) =>
                      void handleSave({
                        ...cfg,
                        strategy: v as DesktopConfig['strategy'],
                      })
                    }
                  >
                    <SelectTrigger id="desk-strategy" font="normal" className="w-full text-xs">
                      <SelectValue font="normal" />
                    </SelectTrigger>
                    <SelectContent font="normal">
                      {(Object.keys(STRATEGY_LABELS) as DesktopConfig['strategy'][]).map((k) => (
                        <SelectItem key={k} value={k}>
                          {STRATEGY_LABELS[k]}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>

                <div className="space-y-2">
                  <Label font="normal" htmlFor="desk-budget" className="text-xs text-[#9c8d77]">
                    Budget (Divine Orbs)
                  </Label>
                  <Input
                    id="desk-budget"
                    font="normal"
                    type="number"
                    min="1"
                    step="5"
                    value={cfg.budget_div}
                    onChange={(e) =>
                      void handleSave({
                        ...cfg,
                        budget_div: Math.max(1, Number(e.target.value) || 50),
                      })
                    }
                    className="w-full font-mono text-xs"
                  />
                </div>

                <div className="space-y-2">
                  <Label font="normal" htmlFor="desk-interval" className="text-xs text-[#9c8d77]">
                    Scan Interval (ms)
                  </Label>
                  <Input
                    id="desk-interval"
                    font="normal"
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
                    className="w-full font-mono text-xs"
                  />
                </div>

                <div className="space-y-2">
                  <Label font="normal" htmlFor="desk-models" className="text-xs text-[#9c8d77]">
                    ONNX Models Folder (optional override)
                  </Label>
                  <Input
                    id="desk-models"
                    font="normal"
                    value={cfg.models_dir}
                    onChange={(e) => setCfg({ ...cfg, models_dir: e.target.value })}
                    onBlur={() => void handleSave(cfg)}
                    placeholder={status.models_dir || 'Auto-detected'}
                    className="w-full font-mono text-xs"
                  />
                </div>
              </CardContent>
            </Card>

            {/* QoL Toggles */}
            <Card font="normal" className="mx-1.5">
              <CardContent font="normal" className="p-5 grid grid-cols-1 sm:grid-cols-2 gap-4">
                <div className="flex items-center gap-3">
                  <Checkbox
                    id="dchk-thin"
                    font="normal"
                    checked={cfg.auto_skip_thin_walls}
                    onCheckedChange={(v) =>
                      void handleSave({ ...cfg, auto_skip_thin_walls: v === true })
                    }
                  />
                  <Label htmlFor="dchk-thin" font="normal" className="text-xs cursor-pointer">
                    Auto-skip thin dust walls
                  </Label>
                </div>

                <div className="flex items-center gap-3">
                  <Checkbox
                    id="dchk-keep"
                    font="normal"
                    checked={cfg.keep_ocr_running}
                    onCheckedChange={(v) =>
                      void handleSave({ ...cfg, keep_ocr_running: v === true })
                    }
                  />
                  <Label htmlFor="dchk-keep" font="normal" className="text-xs cursor-pointer">
                    Keep OCR running (no Alt hold)
                  </Label>
                </div>

                <div className="flex items-center gap-3">
                  <Checkbox
                    id="dchk-push"
                    font="normal"
                    checked={cfg.push_live_enabled}
                    onCheckedChange={(v) =>
                      void handleSave({ ...cfg, push_live_enabled: v === true })
                    }
                  />
                  <Label
                    htmlFor="dchk-push"
                    font="normal"
                    className="inline-flex items-center gap-1.5 text-xs cursor-pointer"
                  >
                    <Radio className="h-3.5 w-3.5 text-[#4ade80]" /> Push live OCR to Team Desk
                  </Label>
                </div>

                <div className="flex items-center gap-3">
                  <Checkbox
                    id="dchk-tray"
                    font="normal"
                    checked={cfg.minimize_to_tray}
                    onCheckedChange={(v) =>
                      void handleSave({ ...cfg, minimize_to_tray: v === true })
                    }
                  />
                  <Label htmlFor="dchk-tray" font="normal" className="text-xs cursor-pointer">
                    Minimize to System Tray on close
                  </Label>
                </div>
              </CardContent>
            </Card>

            {/* Latest Live Result Summary */}
            {latestReport && (
              <Card font="normal" className="mx-1.5">
                <CardHeader font="retro" className="flex flex-row items-center justify-between pb-2">
                  <CardTitle font="retro" className="text-[11px] text-[#e3c47a]">
                    Latest OCR Result
                  </CardTitle>
                  <Badge font="normal" variant="secondary" className="font-mono text-[11px]">
                    {latestReport.status} • {latestReport.ocr_ms.toFixed(1)} ms
                  </Badge>
                </CardHeader>
                <CardContent font="normal" className="space-y-2.5 text-xs">
                  <div className="text-[#c7b89e]">
                    Pair: <strong>{latestReport.want_name || '?'}</strong> &harr;{' '}
                    <strong>{latestReport.have_name || '?'}</strong> • Tiers: Avail{' '}
                    {latestReport.available_count} / Comp {latestReport.competing_count}
                  </div>
                  {latestReport.plan_response?.plan && (
                    <div className="rounded border-2 border-[#4a3922] bg-[#120e0a] p-3 space-y-1 text-[#ebe0cc]">
                      <div className="font-bold text-[#4ade80]">
                        {latestReport.plan_response.plan.verdict} —{' '}
                        {latestReport.plan_response.plan.verdict_reason}
                      </div>
                      <div>• {latestReport.plan_response.plan.step1_text}</div>
                      <div>• {latestReport.plan_response.plan.step2_text}</div>
                      {latestReport.plan_response.plan.alt_hop_text && (
                        <div className="text-[#38bdf8]">
                          • {latestReport.plan_response.plan.alt_hop_text}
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
          <div className="h-[calc(100vh-3rem)] flex flex-col gap-3 px-1.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className="retro text-xs text-[#f4d78b]">
                Market Desk (Compact — {cfg.server_url})
              </h2>
              <Badge font="normal" variant="outline" className="text-[11px]">
                Opportunities &bull; Live Coverage &bull; Manual Book
              </Badge>
            </div>
            <Card font="normal" className="flex-1 overflow-hidden">
              <CardContent font="normal" className="p-0 h-full">
                <iframe
                  src={compactUrl}
                  title="Hideout Warrior Market Desk"
                  className="w-full h-full border-0 bg-[#0d0b09]"
                />
              </CardContent>
            </Card>
          </div>
        )}

        {tab === 'calibration' && (
          <div className="space-y-5 max-w-3xl">
            <div className="flex flex-wrap items-center justify-between gap-3 px-1.5">
              <div>
                <h2 className="retro text-xs text-[#f4d78b]">
                  Capture Coordinates (Physical Pixels)
                </h2>
                <p className="text-[11px] text-[#9c8d77] mt-1">
                  Set delay, click Draw Box, switch to PoE 2 &amp; hold Alt before screen freezes.
                </p>
              </div>
              <div className="flex items-center gap-3">
                <div className="flex items-center gap-2">
                  <Label font="normal" htmlFor="cal-delay" className="text-[11px] text-[#c7b89e]">
                    Delay (sec)
                  </Label>
                  <Input
                    id="cal-delay"
                    font="normal"
                    type="number"
                    min={0}
                    max={10}
                    value={calDelaySec}
                    onChange={(e) =>
                      setCalDelaySec(Math.max(0, Math.min(10, Number(e.target.value) || 0)))
                    }
                    className="w-20 font-mono text-xs"
                  />
                </div>
                <Button
                  type="button"
                  font="normal"
                  size="sm"
                  onClick={() => void toggleBoxes()}
                >
                  {status.show_boxes ? 'Hide Boxes (F10)' : 'Show Boxes (F10)'}
                </Button>
              </div>
            </div>

            {([
              ['alt_box', 'ALT Market Ratio Box (Available + Competing Trades)'],
              ['want_box', 'I WANT Currency Label Box'],
              ['have_box', 'I HAVE Currency Label Box'],
            ] as const).map(([field, title]) => {
              const r = cfg[field];
              const isBusy = calibratingTarget === field;
              return (
                <Card key={field} font="normal" className="mx-1.5">
                  <CardHeader
                    font="retro"
                    className="flex flex-row items-center justify-between gap-2 pb-2"
                  >
                    <CardTitle font="retro" className="text-[11px] text-[#e3c47a]">
                      {title}
                    </CardTitle>
                    <Button
                      type="button"
                      font="normal"
                      size="sm"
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
                  <CardContent font="normal" className="grid grid-cols-4 gap-4">
                    {(['x', 'y', 'w', 'h'] as const).map((dim) => (
                      <div key={dim} className="space-y-1.5">
                        <Label
                          font="normal"
                          htmlFor={`${field}-${dim}`}
                          className="uppercase text-xs text-[#9c8d77]"
                        >
                          {dim}
                        </Label>
                        <Input
                          id={`${field}-${dim}`}
                          font="normal"
                          type="number"
                          value={r[dim]}
                          onChange={(e) => {
                            const updated = {
                              ...cfg,
                              [field]: { ...r, [dim]: Number(e.target.value) || 0 },
                            };
                            void handleSave(updated);
                          }}
                          className="w-full font-mono text-xs"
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
            <div className="flex flex-wrap items-center justify-between gap-3 px-1.5">
              <h2 className="retro text-xs text-[#f4d78b]">
                Rust ONNX OCR Debug Log
              </h2>
              <div className="flex gap-3">
                <Button type="button" font="normal" size="sm" onClick={() => void runTestScan()}>
                  Run Test Scan (F8)
                </Button>
                <Button
                  type="button"
                  font="normal"
                  size="sm"
                  variant="outline"
                  onClick={() => setLogs([])}
                >
                  Clear
                </Button>
              </div>
            </div>

            {logs.length === 0 ? (
              <Card font="normal" className="mx-1.5">
                <CardContent font="normal" className="p-6 text-center text-[#9c8d77]">
                  No OCR scans yet. Click <strong>Run Test Scan (F8)</strong> or start Overlay and hold Alt in PoE 2.
                </CardContent>
              </Card>
            ) : (
              <div className="space-y-3 px-1.5">
                {logs.map((rep, idx) => (
                  <Card key={`${rep.timestamp_ms}-${idx}`} font="normal">
                    <CardContent font="normal" className="p-3.5 space-y-1.5 font-mono text-[11px]">
                      <div className="flex flex-wrap justify-between gap-2 text-[#e3c47a]">
                        <span>
                          [{new Date(rep.timestamp_ms).toLocaleTimeString()}] Status: {rep.status} | AltHeld:{' '}
                          {rep.alt_held ? 'YES' : 'NO'}
                        </span>
                        <span>
                          Time: {rep.ocr_ms.toFixed(1)} ms | Boxes: {rep.raw_boxes.length}
                        </span>
                      </div>
                      <div className="text-[#ebe0cc]">
                        WANT: &apos;{rep.want_name}&apos; | HAVE: &apos;{rep.have_name}&apos; | Tiers: A=
                        {rep.available_count}, C={rep.competing_count}
                      </div>
                      {rep.error && <div className="text-[#f87171]">Error: {rep.error}</div>}
                      {rep.raw_boxes.length > 0 && (
                        <div className="text-[#9c8d77] break-all">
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
