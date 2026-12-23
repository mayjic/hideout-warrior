import { useEffect, useState } from 'react';
import {
  Camera,
  CheckCircle2,
  Crosshair,
  FlaskConical,
  RefreshCw,
  Trash2,
} from 'lucide-react';
import {
  Badge,
  Button,
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
  Select,
  Switch,
  Tabs,
} from '@/components/ui';
import { CurrencyIcon } from '@/components/CurrencyIcon';
import { api, isTauri } from '@/lib/api';
import type {
  AppConfig,
  CalibrationTarget,
  IconHashEntry,
  RuntimeInfo,
  ScreenRect,
} from '@/types';

export interface CalibratePageProps {
  config: AppConfig;
  runtime: RuntimeInfo;
  iconHashes: IconHashEntry[];
  onSaveConfig: (next: AppConfig) => Promise<boolean>;
  onNotify: (msg: string, tone?: 'gold' | 'emerald' | 'rose' | 'zinc') => void;
}

type CalibrateTab = 'exchange' | 'ratio' | 'want-have' | 'beta';

function formatRect(rect?: ScreenRect | null): string {
  if (!rect || rect.w <= 0 || rect.h <= 0) return 'Auto (H-Scaled)';
  return `(${rect.x}, ${rect.y}) ${rect.w}×${rect.h}`;
}

export function CalibratePage({
  config,
  runtime,
  iconHashes,
  onSaveConfig,
  onNotify,
}: CalibratePageProps) {
  const [displays, setDisplays] = useState<Array<{ id: string; bounds: ScreenRect; primary: boolean }>>([]);
  useEffect(() => { void api.getCaptureDisplays().then(setDisplays).catch(() => setDisplays([])); }, []);
  const [activeTab, setActiveTab] = useState<CalibrateTab>('exchange');
  const [previewHeight, setPreviewHeight] = useState<number>(runtime.windowHeight || 1440);
  const [testingAnchor, setTestingAnchor] = useState(false);
  const [anchorTestSummary, setAnchorTestSummary] = useState<string | null>(null);
  const [verifiedSlots, setVerifiedSlots] = useState<number>(0);

  // Beta sub-settings (local UI state synced with betaEnabled)
  const [passiveWatcherOn, setPassiveWatcherOn] = useState(true);
  const [watcherPollMs, setWatcherPollMs] = useState(750);
  const [autoCaptureMismatch, setAutoCaptureMismatch] = useState(false);
  const [savingSnapshot, setSavingSnapshot] = useState(false);

  const scaleFactor = (previewHeight / 1080).toFixed(3);
  const hudSticky = config.hudSticky ?? true;

  async function handleSnipBox(target: CalibrationTarget) {
    if (!isTauri()) {
      onNotify('Manual drag-to-snip overlay requires the Windows desktop app.', 'gold');
      return;
    }
    try {
      const delay = config.calibrationDelaySecs ?? 3;
      await api.startCalibration(target, delay);
      onNotify(
        delay > 0
          ? `Capturing in ${delay}s — switch to PoE 2 & hold Alt if calibrating Market Ratio.`
          : `Drag to draw ${target} override box on screen (Esc to cancel).`,
        'gold'
      );
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Failed to start calibration overlay';
      onNotify(msg, 'rose');
    }
  }

  async function handleClearOverride(target: CalibrationTarget) {
    const next: AppConfig = { ...config, [target]: null };
    if (!(await onSaveConfig(next))) return;
    onNotify(`Cleared ${target} override — reverted to H-scaled Auto-Anchor.`, 'emerald');
  }

  async function handleTestAnchor() {
    setTestingAnchor(true);
    try {
      const res = await api.testExchangeAnchor();
      setVerifiedSlots(res.slotsDetected);
      setAnchorTestSummary(
        `${res.message} · Anchor (${res.anchorRect.x}, ${res.anchorRect.y}) ${res.anchorRect.w}×${res.anchorRect.h}`
      );
      onNotify(`Anchor verified: ${res.slotsDetected}/10 slots aligned.`, 'emerald');
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Anchor test unavailable';
      setAnchorTestSummary(msg);
      onNotify(msg, 'rose');
    } finally {
      setTestingAnchor(false);
    }
  }

  async function handleSaveDebugSnapshot() {
    setSavingSnapshot(true);
    try {
      const res = await api.saveDebugSnapshot('manual-calibrate');
      onNotify(`Debug snapshot saved to ${res.path}`, 'emerald');
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Could not save debug snapshot';
      onNotify(msg, 'rose');
    } finally {
      setSavingSnapshot(false);
    }
  }

  return (
    <div className="flex flex-col gap-[18px]">
      <div className="flex flex-wrap items-center gap-3">
        <label htmlFor="capture-display">Capture target</label>
        <Select id="capture-display" value={config.captureDisplayId ?? ''} onChange={(e) => void onSaveConfig({ ...config, captureDisplayId: e.target.value })}>
          <option value="">Auto: PoE 2 window</option>
          {displays.map((display, index) => <option key={display.id} value={display.id}>Display {index + 1}{display.primary ? ' (Primary)' : ''} — {display.bounds.w}×{display.bounds.h} ({display.bounds.x}, {display.bounds.y})</option>)}
          {config.captureDisplayId && !displays.some((d) => d.id === config.captureDisplayId) && <option value={config.captureDisplayId}>Selected display unavailable</option>}
        </Select>
      </div>
      <Tabs<CalibrateTab>
        value={activeTab}
        onChange={setActiveTab}
        tabs={[
          { id: 'exchange', label: 'Currency Exchange' },
          { id: 'ratio', label: 'Market Ratio' },
          { id: 'want-have', label: 'I Want / I Have' },
          {
            id: 'beta',
            label: 'Beta',
            count: config.betaEnabled ? 'ON' : 'OFF',
            icon: <FlaskConical className="h-3.5 w-3.5" />,
          },
        ]}
      />

      {/* Tab 4.1: Currency Exchange */}
      {activeTab === 'exchange' && (
        <Card>
          <CardHeader className="flex-wrap">
            <div>
              <CardTitle>Auto-Anchor Window &amp; H-Scaled 2&times;5 Grid</CardTitle>
              <CardDescription>
                Automatically scales all 10 slot coordinates from PoE 2 window height (H) across 1080p, 1440p, ultrawide, and 4K.
              </CardDescription>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <Select
                value={String(previewHeight)}
                onChange={(e) => setPreviewHeight(Number(e.target.value))}
              >
                <option value="1080">1920 &times; 1080 (1.000&times;)</option>
                <option value="1440">2560 &times; 1440 (1.333&times;)</option>
                <option value="2160">3840 &times; 2160 (2.000&times;)</option>
              </Select>
              <Button
                variant="gold"
                size="sm"
                disabled={testingAnchor}
                onClick={() => void handleTestAnchor()}
              >
                <RefreshCw className={`h-3.5 w-3.5 ${testingAnchor ? 'animate-spin' : ''}`} />
                Test Anchor
              </Button>
            </div>
          </CardHeader>

          <CardContent className="flex flex-col gap-4">
            <div className="flex flex-wrap items-center justify-between gap-4 rounded-[9px] border border-[#27272a] bg-[#0c0c0e] px-4 py-3">
              <Switch
                checked={config.autoAnchor}
                onCheckedChange={(v) => void onSaveConfig({ ...config, autoAnchor: v })}
                label="Auto-Anchor Geometry (Recommended)"
                description="Uses the visible Currency Exchange panel first. Turn off to prefer saved regions."
              />

              <div className="flex items-center gap-2">
                <span className="mono text-[11.5px] text-[#a1a1aa]">
                  Box: {formatRect(config.exchangeBox)}
                </span>
                <Select
                  value={String(config.calibrationDelaySecs ?? 3)}
                  onChange={(e) =>
                    void onSaveConfig({ ...config, calibrationDelaySecs: Number(e.target.value) })
                  }
                  aria-label="Calibration Delay"
                >
                  <option value="0">0s Delay</option>
                  <option value="3">3s Delay</option>
                  <option value="5">5s Delay</option>
                  <option value="8">8s Delay</option>
                </Select>
                <Button
                  size="sm"
                  variant="default"
                  onClick={() => void handleSnipBox('exchangeBox')}
                >
                  <Crosshair className="h-3.5 w-3.5" />
                  Manual Box Override
                </Button>
                {config.exchangeBox && (
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => void handleClearOverride('exchangeBox')}
                    title="Reset override"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </Button>
                )}
              </div>
            </div>

            {/* H-Scaled 2x5 Visual Grid Preview */}
            <div className="relative overflow-hidden rounded-[12px] border border-[#27272a] bg-[#070709] p-4">
              <div
                className="pointer-events-none absolute inset-0"
                style={{
                  backgroundImage:
                    'linear-gradient(to right, rgba(255,255,255,0.025) 1px, transparent 1px), linear-gradient(to bottom, rgba(255,255,255,0.025) 1px, transparent 1px)',
                  backgroundSize: '28px 28px',
                }}
              />
              <div className="relative z-10 rounded-[10px] border-[1.5px] border-dashed border-[#d4af37] bg-[#09090b]/75 p-3.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <Badge variant="gold">
                      {config.exchangeBox && !config.autoAnchor ? 'CUSTOM OVERRIDE' : 'AUTO-ANCHOR'}
                    </Badge>
                    <span className="mono text-[11.5px] text-[#a1a1aa]">
                      Scale H/1080 = {scaleFactor}&times; &middot; Window {runtime.windowWidth}&times;
                      {runtime.windowHeight}
                    </span>
                  </div>
                  <Badge variant={verifiedSlots > 0 ? 'emerald' : 'zinc'} className="mono">
                    {anchorTestSummary ?? 'Grid Ready (2×5 H-Scaled)'}
                  </Badge>
                </div>

                <div className="mt-3 grid grid-cols-2 gap-2 sm:grid-cols-5">
                  {Array.from({ length: 10 }, (_, i) => {
                    const ok = i < verifiedSlots;
                    return (
                      <div
                        key={i}
                        className={`mono rounded-[6px] border px-2.5 py-2 text-[10.5px] ${
                          ok
                            ? 'border-[#10b981] bg-[#10b981]/10 text-[#6ee7b7]'
                            : 'border-[#d4af37]/45 bg-[#d4af37]/[0.05] text-[#a1a1aa]'
                        }`}
                      >
                        <div className="flex items-center justify-between">
                          <span>Slot #{i + 1}</span>
                          {ok && <CheckCircle2 className="h-3 w-3 text-[#34d399]" />}
                        </div>
                        <div className="mt-1 text-[9.5px] text-[#71717a]">
                          Buy | Sell | Status
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            </div>
          </CardContent>
        </Card>
      )}

      {/* Tab 4.2: Market Ratio */}
      {activeTab === 'ratio' && (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
          <Card>
            <CardHeader>
              <div>
                <CardTitle>Alt-Tooltip OCR Region</CardTitle>
                <CardDescription>
                  Captures Available &amp; Competing trades while holding Alt over Market Ratio.
                </CardDescription>
              </div>
              <Badge variant={config.altBox ? 'gold' : 'emerald'}>
                {config.altBox ? (config.autoAnchor ? 'Fallback Set' : 'Override Set') : 'Auto ROI'}
              </Badge>
            </CardHeader>
            <CardContent className="flex flex-col gap-4">
              <div className="flex items-center justify-between rounded-[9px] border border-[#27272a] bg-[#0c0c0e] px-3 py-2.5">
                <span className="mono text-[11.5px] text-[#a1a1aa]">
                  Region: {formatRect(config.altBox)}
                </span>
                <div className="flex items-center gap-1.5">
                  <Button
                    size="sm"
                    variant="gold"
                    onClick={() => void handleSnipBox('altBox')}
                  >
                    <Crosshair className="h-3.5 w-3.5" />
                    Snip Alt Tooltip
                  </Button>
                  {config.altBox && (
                    <Button
                      size="sm"
                      variant="ghost"
                      onClick={() => void handleClearOverride('altBox')}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </Button>
                  )}
                </div>
              </div>

              <div className="rounded-[10px] border border-[#27272a] bg-[#0b0b0e] p-4">
                <div className="mono mx-auto max-w-[320px] rounded-[8px] border border-[#3f3f46] bg-[#0e0e11] p-3 text-[11.5px]">
                  <div className="border-b border-[#27272a] pb-1.5 text-center text-[#e5c354]">
                    MARKET RATIO (ALT)
                  </div>
                  <div className="mt-2 rounded-[6px] border border-dashed border-[#10b981] bg-[#10b981]/[0.06] p-2">
                    <div className="mb-1 text-[10px] text-[#34d399]">
                      ZONE A &middot; AVAILABLE TRADES
                    </div>
                    <div className="flex justify-between">
                      <span>1 : 1.78</span>
                      <span className="text-[#71717a]">Stock: 18</span>
                    </div>
                    <div className="flex justify-between">
                      <span>1 : 1.80</span>
                      <span className="text-[#71717a]">Stock: 420</span>
                    </div>
                  </div>
                  <div className="mt-2 rounded-[6px] border border-dashed border-[#d4af37] bg-[#d4af37]/[0.06] p-2">
                    <div className="mb-1 text-[10px] text-[#e5c354]">
                      ZONE B &middot; COMPETING TRADES
                    </div>
                    <div className="flex justify-between">
                      <span>1 : 1.94</span>
                      <span className="text-[#71717a]">Queue: 90</span>
                    </div>
                    <div className="flex justify-between">
                      <span>1 : 1.90</span>
                      <span className="text-[#71717a]">Queue: 340</span>
                    </div>
                  </div>
                </div>
              </div>
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <div>
                <CardTitle>HUD Linger &amp; Sticky Behavior</CardTitle>
                <CardDescription>
                  Controls how long the Pathway HUD stays visible after releasing Alt.
                </CardDescription>
              </div>
            </CardHeader>
            <CardContent className="flex flex-col gap-5">
              <Switch
                checked={hudSticky}
                onCheckedChange={(v) => void onSaveConfig({ ...config, hudSticky: v })}
                label="Sticky Until Next Alt Scan"
                description="Keeps your last Alt scan pinned indefinitely in both the HUD and main window."
              />

              <div className="flex flex-col gap-2">
                <div className="flex items-center justify-between text-[12px]">
                  <span className="font-medium text-[#a1a1aa]">
                    Auto-Fade HUD Linger Duration
                  </span>
                  <span className="mono font-semibold text-[#e5c354]">
                    {config.hudLingerSecs}s
                  </span>
                </div>
                <input
                  type="range"
                  min={5}
                  max={60}
                  step={1}
                  value={config.hudLingerSecs}
                  onChange={(e) =>
                    void onSaveConfig({
                      ...config,
                      hudLingerSecs: Number(e.target.value),
                    })
                  }
                  className="w-full accent-[#d4af37] cursor-pointer"
                />
                <div className="flex justify-between text-[11px] text-[#71717a]">
                  <span>5s (Quick)</span>
                  <span>30s</span>
                  <span>60s (Extended)</span>
                </div>
              </div>

              <div className="rounded-[9px] border border-[#d4af37]/32 bg-[#d4af37]/10 px-3.5 py-2.5 text-[12px] text-[#f6e08b]">
                {hudSticky
                  ? 'Active mode: Sticky — HUD stays visible after releasing Alt until your next scan or manual dismiss.'
                  : `Active mode: Auto-Fade — HUD lingers for ${config.hudLingerSecs}s after releasing Alt.`}
              </div>

              <div className="mono flex flex-wrap items-center justify-between gap-2 rounded-[9px] border border-[#27272a] bg-[#0c0c0e] px-3.5 py-2.5 text-[11px] text-[#a1a1aa]">
                <span><strong className="text-[#e5c354]">F8</strong> Rescan Ratio</span>
                <span><strong className="text-[#e5c354]">F9</strong> Toggle HUD</span>
                <span><strong className="text-[#e5c354]">F10</strong> Toggle Session</span>
              </div>
            </CardContent>
          </Card>
        </div>
      )}

      {/* Tab 4.3: I Want / I Have */}
      {activeTab === 'want-have' && (
        <div className="flex flex-col gap-4">
          <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
            {(
              [
                {
                  key: 'wantBox' as const,
                  title: 'Top Bar: "I Want" Slot Override',
                  desc: 'Perceptual icon-hash crop for the currency you are buying.',
                  rect: config.wantBox,
                },
                {
                  key: 'haveBox' as const,
                  title: 'Top Bar: "I Have" Slot Override',
                  desc: 'Perceptual icon-hash crop for the currency you are paying.',
                  rect: config.haveBox,
                },
              ] as const
            ).map((item) => (
              <Card key={item.key}>
                <CardHeader>
                  <div>
                    <CardTitle>{item.title}</CardTitle>
                    <CardDescription>{item.desc}</CardDescription>
                  </div>
                  <Badge variant={item.rect ? 'gold' : 'emerald'}>
                    {item.rect ? 'Custom' : 'Auto'}
                  </Badge>
                </CardHeader>
                <CardContent className="flex items-center justify-between gap-2">
                  <span className="mono text-[12px] text-[#a1a1aa]">
                    {formatRect(item.rect)}
                  </span>
                  <div className="flex items-center gap-1.5">
                    <Button
                      size="sm"
                      variant="gold"
                      onClick={() => void handleSnipBox(item.key)}
                    >
                      <Crosshair className="h-3.5 w-3.5" />
                      Snip Box
                    </Button>
                    {item.rect && (
                      <Button
                        size="sm"
                        variant="ghost"
                        onClick={() => void handleClearOverride(item.key)}
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </Button>
                    )}
                  </div>
                </CardContent>
              </Card>
            ))}
          </div>

          <Card>
            <CardHeader>
              <div>
                <CardTitle>Registered 64-bit Perceptual Icon Hashes</CardTitle>
                <CardDescription>
                  Identifies any arbitrary PoE 2 currency via 16&times;16 luminance hashing — immune to font scaling and OCR typos.
                </CardDescription>
              </div>
              <Badge variant="gold">{iconHashes.length} Registered</Badge>
            </CardHeader>
            <div className="overflow-x-auto">
              <table className="w-full border-collapse text-left">
                <thead>
                  <tr className="border-b border-[#27272a] bg-white/[0.015] text-[11px] font-semibold uppercase tracking-wider text-[#71717a]">
                    <th className="px-4 py-2.5">Currency</th>
                    <th className="px-4 py-2.5">Asset ID</th>
                    <th className="px-4 py-2.5">pHash64 Fingerprint</th>
                    <th className="px-4 py-2.5">Status</th>
                  </tr>
                </thead>
                <tbody>
                  {iconHashes.map((entry) => (
                    <tr
                      key={`${entry.assetId}-${entry.phashHex}`}
                      className="border-b border-[#1e1e22] text-[12.5px] last:border-none"
                    >
                      <td className="px-4 py-2.5">
                        <div className="flex items-center gap-2.5">
                          <CurrencyIcon
                            assetId={entry.assetId}
                            displayName={entry.displayName}
                            iconUrl={entry.iconUrl}
                            size="sm"
                          />
                          <span className="font-medium text-[#fafafa]">
                            {entry.displayName}
                          </span>
                        </div>
                      </td>
                      <td className="mono px-4 py-2.5 text-[#a1a1aa]">{entry.assetId}</td>
                      <td className="mono px-4 py-2.5 text-[#e5c354]">{entry.phashHex}</td>
                      <td className="px-4 py-2.5">
                        <Badge variant="emerald">Verified</Badge>
                      </td>
                    </tr>
                  ))}
                  {iconHashes.length === 0 && (
                    <tr>
                      <td colSpan={4} className="px-4 py-8 text-center text-[#71717a]">
                        Icon hashes are learned automatically during your first Exchange scan.
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
            </div>
          </Card>
        </div>
      )}

      {/* Tab 4.4: Beta (Grouped cleanly inside Calibrate) */}
      {activeTab === 'beta' && (
        <div className="flex flex-col gap-4">
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-[9px] border border-[#d4af37]/32 bg-[#d4af37]/10 px-4 py-3 text-[#f6e08b]">
            <div>
              <div className="text-[13px] font-semibold">
                Opt-In Experimental Capture &amp; Watcher Features
              </div>
              <div className="text-[11.5px] opacity-85">
                Enable continuous passive slot monitoring and diagnostic ROI snapshots.
              </div>
            </div>
            <Switch
              checked={config.betaEnabled}
              onCheckedChange={(v) => void onSaveConfig({ ...config, betaEnabled: v })}
              label={config.betaEnabled ? 'Beta Enabled' : 'Disabled'}
            />
          </div>

          <div
            className={`grid grid-cols-1 gap-4 lg:grid-cols-2 transition-opacity ${
              config.betaEnabled ? '' : 'pointer-events-none opacity-45 grayscale-[0.4]'
            }`}
          >
            <Card>
              <CardHeader>
                <CardTitle>
                  <span>Continuous Passive Watcher</span>
                  <Badge variant="amber">BETA</Badge>
                </CardTitle>
              </CardHeader>
              <CardContent className="flex flex-col gap-4">
                <Switch
                  checked={passiveWatcherOn}
                  onCheckedChange={setPassiveWatcherOn}
                  label="Frame-Diff Passive Slot Watcher"
                  description="Detects order fills & compactions automatically while Currency Exchange is open."
                />
                <div className="flex flex-col gap-1.5">
                  <div className="flex items-center justify-between text-[12px]">
                    <span className="text-[#a1a1aa]">Diff Poll Interval</span>
                    <span className="mono text-[#e5c354]">{watcherPollMs} ms</span>
                  </div>
                  <input
                    type="range"
                    min={250}
                    max={2000}
                    step={250}
                    value={watcherPollMs}
                    onChange={(e) => setWatcherPollMs(Number(e.target.value))}
                    className="w-full accent-[#d4af37] cursor-pointer"
                  />
                </div>
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle>
                  <span>Debug Snapshot &amp; Heuristics</span>
                  <Badge variant="amber">BETA</Badge>
                </CardTitle>
              </CardHeader>
              <CardContent className="flex flex-col gap-4">
                <Switch
                  checked={autoCaptureMismatch}
                  onCheckedChange={setAutoCaptureMismatch}
                  label="Auto-Capture on Parse Mismatch"
                  description="Saves cropped tooltip ROI and raw OCR trace locally for bug reports."
                />
                <div>
                  <Button
                    size="sm"
                    variant="gold"
                    disabled={savingSnapshot}
                    onClick={() => void handleSaveDebugSnapshot()}
                  >
                    <Camera className="h-3.5 w-3.5" />
                    {savingSnapshot ? 'Saving...' : 'Save Debug Snapshot'}
                  </Button>
                </div>
              </CardContent>
            </Card>
          </div>
        </div>
      )}
    </div>
  );
}
