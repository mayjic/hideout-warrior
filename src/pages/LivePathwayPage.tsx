import { useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  Bot,
  CheckCircle2,
  Copy,
  Download,
  Pin,
  RefreshCw,
  Send,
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
  Input,
  Switch,
  Tabs,
} from '@/components/ui';
import { CurrencyIcon } from '@/components/CurrencyIcon';
import { api, isTauri } from '@/lib/api';
import {
  copyToClipboard,
  formatAge,
  formatAssetName,
  formatInt,
  formatNumber,
  formatPct,
  formatSigned,
  formatTimeShort,
} from '@/lib/format';
import type {
  AdvisorMessage,
  AppConfig,
  FlipPathway,
  LiveOrderBook,
  MarketPair,
  TierPayload,
} from '@/types';

export interface LivePathwayPageProps {
  pinnedBook: LiveOrderBook | null;
  pathways: FlipPathway[];
  scanHistory: LiveOrderBook[];
  opportunities: MarketPair[];
  config: AppConfig;
  onRescan: () => Promise<void>;
  onPinBook: (bookId: string) => Promise<void>;
  onToggleHudSticky: (sticky: boolean) => Promise<void>;
  onNotify: (msg: string, tone?: 'gold' | 'emerald' | 'rose' | 'zinc') => void;
}

type LiveTab = 'execution' | 'orderbook' | 'history' | 'advisor';

const QUICK_PROMPTS = [
  'Best flip for my current wallet?',
  'Check my 10 slots for undercuts',
  'Analyze bait-wall risk on pinned pair',
  'Highest Profit/10k Gold play right now?',
];

function formatProviderHost(baseUrl: string, protocol: string): string {
  try {
    const u = new URL(baseUrl);
    if (u.hostname.includes('openlux')) return 'OpenLux';
    if (u.hostname.includes('openrouter')) return 'OpenRouter';
    if (u.hostname === 'localhost' || u.hostname === '127.0.0.1') return 'Ollama / Local';
    return u.hostname;
  } catch {
    return protocol.toUpperCase();
  }
}

function tierRate(t: TierPayload): number {
  if (t.left <= 0) return 0;
  return t.right / t.left;
}

export function LivePathwayPage({
  pinnedBook,
  pathways,
  scanHistory,
  opportunities,
  config,
  onRescan,
  onPinBook,
  onToggleHudSticky,
  onNotify,
}: LivePathwayPageProps) {
  const [activeTab, setActiveTab] = useState<LiveTab>('execution');
  const [nowMs, setNowMs] = useState<number>(() => Date.now());
  const [rescanning, setRescanning] = useState(false);
  const [flagBaitInBook, setFlagBaitInBook] = useState(true);

  // AI Advisor state
  const [messages, setMessages] = useState<AdvisorMessage[]>([
    {
      id: 'welcome',
      role: 'assistant',
      content:
        'Ready to analyze your live Alt-scanned order books, 10 active Currency Exchange slots, and multi-asset wallet. Ask a question or pick a quick prompt below.',
      timestampMs: Date.now(),
      modeUsed: config.aiToolMode,
      modelUsed: config.aiModel || 'auto',
    },
  ]);
  const [chatInput, setChatInput] = useState('');
  const [chatLoading, setChatLoading] = useState(false);
  const chatBottomRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const id = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, []);

  useEffect(() => {
    chatBottomRef.current?.scrollIntoView({ behavior: 'smooth' });
  }, [messages, chatLoading]);

  const takerPath = useMemo(
    () => pathways.find((p) => p.mode.toUpperCase() === 'TAKER') ?? pathways[0] ?? null,
    [pathways]
  );
  const makerPath = useMemo(
    () => pathways.find((p) => p.mode.toUpperCase() === 'MAKER') ?? pathways[1] ?? null,
    [pathways]
  );

  const recommendedMode = useMemo(() => {
    if (makerPath && takerPath) {
      return makerPath.profitPer10kGold >= takerPath.profitPer10kGold ? 'MAKER' : 'TAKER';
    }
    return makerPath ? 'MAKER' : 'TAKER';
  }, [makerPath, takerPath]);

  const matchingOpp = useMemo(() => {
    if (!pinnedBook) return null;
    return (
      opportunities.find(
        (o) =>
          (o.baseAsset === pinnedBook.haveAsset && o.quoteAsset === pinnedBook.wantAsset) ||
          (o.baseAsset === pinnedBook.wantAsset && o.quoteAsset === pinnedBook.haveAsset)
      ) ?? null
    );
  }, [opportunities, pinnedBook]);

  const totalTiers = (pinnedBook?.available.length ?? 0) + (pinnedBook?.competing.length ?? 0);

  const allWarnings = useMemo(() => {
    const set = new Set<string>();
    for (const p of pathways) {
      for (const w of p.warnings) set.add(w);
      if (p.driftWarning) set.add(p.driftWarning);
    }
    return Array.from(set);
  }, [pathways]);

  const hasBaitWall = useMemo(
    () =>
      pathways.some((p) => p.legs.some((l) => l.baitWallWarning)) ||
      allWarnings.some((w) => w.toLowerCase().includes('bait')),
    [pathways, allWarnings]
  );

  async function handleRescanClick() {
    setRescanning(true);
    try {
      await onRescan();
    } finally {
      setRescanning(false);
    }
  }

  async function handleCopyRatio(wantQty: number, haveQty: number, label: string) {
    const text = `${Math.round(wantQty)} : ${Math.round(haveQty)}`;
    const ok = await copyToClipboard(text);
    onNotify(
      ok ? `Copied ${label} ratio (${text})` : `Ratio: ${text}`,
      ok ? 'gold' : 'zinc'
    );
  }

  function handleExportCsv() {
    const header = 'Captured,Have,Want,MarketRatio,AvailableTiers,CompetingTiers,Source\n';
    const body = scanHistory
      .map(
        (b) =>
          `"${new Date(b.timestampMs).toISOString()}","${formatAssetName(
            b.haveAsset,
            b.haveName
          )}","${formatAssetName(b.wantAsset, b.wantName)}",${b.marketRatio},${
            b.available.length
          },${b.competing.length},${b.isLive ? 'LIVE' : 'CACHED'}`
      )
      .join('\n');
    const blob = new Blob([header + body], { type: 'text/csv;charset=utf-8;' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `hideout-warrior-scans-${Date.now()}.csv`;
    a.click();
    URL.revokeObjectURL(url);
    onNotify('Exported scan history CSV.', 'emerald');
  }

  async function handleSendPrompt(promptText?: string) {
    const text = (promptText ?? chatInput).trim();
    if (!text || chatLoading) return;

    const browserBlocked = !isTauri() && !config.allowBrowserAiChat;
    if (browserBlocked) {
      onNotify(
        'Browser AI Chat is disabled in Settings -> AI & MCP (opt-in required for remote browsers).',
        'rose'
      );
      return;
    }

    const userMsg: AdvisorMessage = {
      id: `u-${Date.now()}`,
      role: 'user',
      content: text,
      timestampMs: Date.now(),
    };
    const nextHistory = [...messages, userMsg];
    setMessages(nextHistory);
    setChatInput('');
    setChatLoading(true);

    try {
      const resp = await api.sendAdvisorChat(
        text,
        nextHistory.slice(-10).map((m) => ({ role: m.role, content: m.content }))
      );
      setMessages((prev) => [
        ...prev,
        {
          id: `a-${Date.now()}`,
          role: 'assistant',
          content: resp.reply,
          timestampMs: Date.now(),
          modeUsed: resp.modeUsed,
          modelUsed: resp.modelUsed,
        },
      ]);
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'AI Advisor request failed';
      setMessages((prev) => [
        ...prev,
        {
          id: `err-${Date.now()}`,
          role: 'assistant',
          content: `Could not reach AI provider (${msg}). Verify your provider Base URL, API key, and Model ID in Settings -> AI & MCP.`,
          timestampMs: Date.now(),
          modeUsed: 'error',
        },
      ]);
    } finally {
      setChatLoading(false);
    }
  }

  const haveLabel = pinnedBook
    ? formatAssetName(pinnedBook.haveAsset, pinnedBook.haveName)
    : 'No Pair Pinned';
  const wantLabel = pinnedBook
    ? formatAssetName(pinnedBook.wantAsset, pinnedBook.wantName)
    : 'Hold Alt over Market Ratio';

  const maxAvailStock = Math.max(
    1,
    ...(pinnedBook?.available.map((t) => Math.max(0, t.stock)) ?? [1])
  );
  const maxCompStock = Math.max(
    1,
    ...(pinnedBook?.competing.map((t) => Math.max(0, t.stock)) ?? [1])
  );

  const hudSticky = config.hudSticky ?? true;

  return (
    <div className="flex flex-col gap-[18px]">
      {/* Sticky Pinned Pair Top Bar */}
      <div className="flex flex-wrap items-center justify-between gap-4 rounded-[12px] border border-[#d4af37]/32 bg-gradient-to-r from-[#d4af37]/[0.08] via-[#111113]/95 to-[#111113] px-[18px] py-[14px] shadow-[0_8px_24px_rgba(0,0,0,0.28),inset_0_1px_0_rgba(212,175,55,0.12)]">
        <div className="flex items-center gap-3.5">
          <div className="flex items-center gap-1.5">
            {pinnedBook ? (
              <>
                <CurrencyIcon assetId={pinnedBook.haveAsset} displayName={haveLabel} />
                <ArrowRight className="h-3.5 w-3.5 text-[#d4af37]" />
                <CurrencyIcon assetId={pinnedBook.wantAsset} displayName={wantLabel} />
              </>
            ) : (
              <div className="grid h-7 w-7 place-items-center rounded-[8px] border border-[#27272a] bg-[#141417] text-[#71717a]">
                <Pin className="h-3.5 w-3.5" />
              </div>
            )}
          </div>
          <div>
            <div className="flex flex-wrap items-center gap-2 text-[15.5px] font-semibold tracking-[-0.02em] text-[#fafafa]">
              <span>
                {pinnedBook ? `${haveLabel} → ${wantLabel}` : 'No Live Pair Pinned Yet'}
              </span>
              {pinnedBook && (
                <Badge variant={pinnedBook.isLive ? 'emerald' : 'amber'} dot>
                  {pinnedBook.isLive ? 'LIVE ALT' : 'GGG 1H'}
                </Badge>
              )}
              {hasBaitWall && <Badge variant="rose">BAIT-WALL</Badge>}
            </div>
            <div className="mt-0.5 flex flex-wrap items-center gap-2 text-[11.5px] text-[#a1a1aa]">
              <span className="mono">
                {pinnedBook
                  ? `Pinned ${formatAge(pinnedBook.timestampMs, nowMs)} — stays until next Alt scan`
                  : 'Hold Alt over PoE 2 Market Ratio tooltip or click Rescan Now'}
              </span>
              {pinnedBook && (pinnedBook.haveIconHash || pinnedBook.wantIconHash) && (
                <>
                  <span>&middot;</span>
                  <span className="mono text-[#71717a]">
                    Icon-Hash {pinnedBook.haveIconHash?.slice(0, 6) ?? '#----'} &rarr;{' '}
                    {pinnedBook.wantIconHash?.slice(0, 6) ?? '#----'} (Verified)
                  </span>
                </>
              )}
            </div>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-3.5">
          <div className="flex items-center gap-2">
            <Switch
              checked={hudSticky}
              onCheckedChange={(v) => void onToggleHudSticky(v)}
            />
            <span className="text-[12px] text-[#a1a1aa]">
              HUD Linger:{' '}
              <strong className="text-[#fafafa]">
                {hudSticky ? 'Sticky' : `${config.hudLingerSecs}s`}
              </strong>
            </span>
          </div>

          <Button
            variant="gold"
            disabled={rescanning}
            onClick={() => void handleRescanClick()}
          >
            <RefreshCw className={`h-3.5 w-3.5 ${rescanning ? 'animate-spin' : ''}`} />
            {rescanning ? 'Scanning...' : 'Rescan Now'}
          </Button>
        </div>
      </div>

      {/* Internal Tabs */}
      <Tabs<LiveTab>
        value={activeTab}
        onChange={setActiveTab}
        tabs={[
          { id: 'execution', label: 'Pathway & Execution' },
          { id: 'orderbook', label: 'Order Book Tiers', count: totalTiers },
          { id: 'history', label: 'Scan History', count: scanHistory.length },
          {
            id: 'advisor',
            label: 'AI Advisor',
            icon: <Sparkles className="h-3.5 w-3.5" />,
          },
        ]}
      />

      {/* Tab 1.1: Pathway & Execution */}
      {activeTab === 'execution' && (
        <div className="flex flex-col gap-4">
          {/* Risk / Bait-Wall Strip */}
          <div
            className={
              hasBaitWall
                ? 'flex flex-wrap items-center justify-between gap-3 rounded-[9px] border border-[#f43f5e]/30 bg-[#f43f5e]/10 px-3.5 py-2.5 text-[12px] text-[#fecdd3]'
                : 'flex flex-wrap items-center justify-between gap-3 rounded-[9px] border border-[#10b981]/28 bg-[#10b981]/10 px-3.5 py-2.5 text-[12px] text-[#a7f3d0]'
            }
          >
            <div className="flex items-center gap-2.5">
              {hasBaitWall ? (
                <AlertTriangle className="h-4 w-4 shrink-0 text-[#fb7185]" />
              ) : (
                <CheckCircle2 className="h-4 w-4 shrink-0 text-[#34d399]" />
              )}
              <span>
                {allWarnings[0] ??
                  'Clean Order Book — No spoof wall or abnormal drift detected on top tiers.'}
              </span>
            </div>
            <Badge variant={recommendedMode === 'MAKER' ? 'gold' : 'emerald'}>
              Recommended: {recommendedMode}
            </Badge>
          </div>

          {/* Taker vs Maker Split */}
          <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
            {[
              { title: 'Instant Taker Path', subtitle: 'Cross top real liquidity immediately', path: takerPath, kind: 'TAKER' as const },
              { title: 'Limit Maker Path', subtitle: '1-tick undercut ahead of competing queue', path: makerPath, kind: 'MAKER' as const },
            ].map(({ title, subtitle, path, kind }) => {
              const isRec = recommendedMode === kind;
              const leg = path?.legs[0];
              const wantQty = leg?.wantQty ?? Math.round(path?.outputQty ?? 0);
              const haveQty = leg?.haveQty ?? Math.round(path?.inputQty ?? 0);
              const wantUnit = formatAssetName(leg?.toAsset ?? pinnedBook?.wantAsset ?? '');
              const haveUnit = formatAssetName(leg?.fromAsset ?? pinnedBook?.haveAsset ?? '');

              return (
                <Card key={kind} variant={isRec ? 'gold' : 'elevated'}>
                  <CardHeader>
                    <div>
                      <CardTitle>
                        <span>{title}</span>
                        {isRec && <Badge variant="gold">OPTIMAL</Badge>}
                        {leg?.baitWallWarning && <Badge variant="rose">BAIT SKIP</Badge>}
                      </CardTitle>
                      <CardDescription>{subtitle}</CardDescription>
                    </div>
                    <Badge variant={path && path.roiPct > 0 ? 'emerald' : 'zinc'}>
                      {path ? `${formatPct(path.roiPct)} ROI` : '—'}
                    </Badge>
                  </CardHeader>
                  <CardContent>
                    {path ? (
                      <>
                        {/* Exact Whole-Number PoE 2 Input Ratio Box */}
                        <div className="flex flex-wrap items-center justify-between gap-3 rounded-[10px] border border-[#27272a] bg-[#0c0c0e] px-3.5 py-3">
                          <div className="flex items-center gap-4">
                            <div>
                              <div className="text-[10.5px] uppercase tracking-wider text-[#71717a]">
                                I Want (Type Exact)
                              </div>
                              <div className="mono text-[18px] font-semibold text-[#fafafa]">
                                {formatInt(wantQty)}{' '}
                                <span className="font-sans text-[11.5px] font-medium text-[#a1a1aa]">
                                  {wantUnit}
                                </span>
                              </div>
                            </div>
                            <span className="mono text-[18px] font-semibold text-[#d4af37]">:</span>
                            <div>
                              <div className="text-[10.5px] uppercase tracking-wider text-[#71717a]">
                                I Have (Type Exact)
                              </div>
                              <div className="mono text-[18px] font-semibold text-[#fafafa]">
                                {formatInt(haveQty)}{' '}
                                <span className="font-sans text-[11.5px] font-medium text-[#a1a1aa]">
                                  {haveUnit}
                                </span>
                              </div>
                            </div>
                          </div>

                          <Button
                            variant={isRec ? 'gold' : 'default'}
                            size="sm"
                            onClick={() => void handleCopyRatio(wantQty, haveQty, kind)}
                          >
                            <Copy className="h-3 w-3" />
                            Copy {formatInt(wantQty)}:{formatInt(haveQty)}
                          </Button>
                        </div>

                        {/* Metric strip */}
                        <div className="mt-3 grid grid-cols-3 gap-2.5">
                          <div className="rounded-[8px] border border-[#1e1e22] bg-white/[0.02] px-2.5 py-2">
                            <div className="text-[11px] text-[#71717a]">Gold Fee</div>
                            <div className="mono mt-0.5 text-[13.5px] font-semibold text-[#fafafa]">
                              {formatInt(path.totalGold)} g
                            </div>
                          </div>
                          <div className="rounded-[8px] border border-[#1e1e22] bg-white/[0.02] px-2.5 py-2">
                            <div className="text-[11px] text-[#71717a]">Profit / 10k Gold</div>
                            <div className="mono mt-0.5 text-[13.5px] font-semibold text-[#e5c354]">
                              {formatSigned(path.profitPer10kGold, ' ex', 1)}
                            </div>
                          </div>
                          <div className="rounded-[8px] border border-[#1e1e22] bg-white/[0.02] px-2.5 py-2">
                            <div className="text-[11px] text-[#71717a]">Queue Depth</div>
                            <div className="mono mt-0.5 text-[13.5px] font-semibold text-[#fafafa]">
                              {formatInt(leg?.queueDepth ?? 0)}
                            </div>
                          </div>
                        </div>

                        <div className="mt-3 flex items-center justify-between border-t border-[#1e1e22] pt-2.5 text-[12px]">
                          <span className="text-[#71717a]">
                            Effective Rate:{' '}
                            <span className="mono text-[#fafafa]">
                              {formatNumber(leg?.rate ?? pinnedBook?.marketRatio ?? 0, 3)}
                            </span>
                          </span>
                          <span className="mono font-semibold text-[#34d399]">
                            Est. Net {formatSigned(path.profitQty, ' ex', 1)}
                          </span>
                        </div>
                      </>
                    ) : (
                      <div className="py-8 text-center text-[12.5px] text-[#71717a]">
                        Hold Alt over a PoE 2 Market Ratio tooltip to compute {kind} ratios.
                      </div>
                    )}
                  </CardContent>
                </Card>
              );
            })}
          </div>

          {/* LIVE vs GGG 1h Drift Comparison */}
          <Card>
            <CardHeader>
              <div>
                <CardTitle>Live vs GGG 1h Baseline &amp; Gold Efficiency</CardTitle>
                <CardDescription>
                  Compares your fresh Alt-hover order book against the latest hourly GGG API reference.
                </CardDescription>
              </div>
              <div className="flex items-center gap-2">
                <Badge variant="emerald">LIVE ALT</Badge>
                <Badge variant="amber">GGG 1h</Badge>
              </div>
            </CardHeader>
            <CardContent>
              <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
                <div className="rounded-[8px] border border-[#1e1e22] bg-white/[0.02] px-3 py-2.5">
                  <div className="text-[11px] text-[#71717a]">LIVE Alt Ratio</div>
                  <div className="mono mt-1 text-[15px] font-semibold text-[#fafafa]">
                    {pinnedBook ? formatNumber(pinnedBook.marketRatio, 3) : '—'}
                  </div>
                </div>
                <div className="rounded-[8px] border border-[#1e1e22] bg-white/[0.02] px-3 py-2.5">
                  <div className="text-[11px] text-[#71717a]">GGG 1h VWAP</div>
                  <div className="mono mt-1 text-[15px] font-semibold text-[#a1a1aa]">
                    {matchingOpp ? formatNumber(matchingOpp.vwapRate, 3) : '—'}
                  </div>
                </div>
                <div className="rounded-[8px] border border-[#1e1e22] bg-white/[0.02] px-3 py-2.5">
                  <div className="text-[11px] text-[#71717a]">LIVE vs GGG 1h Drift</div>
                  <div className="mono mt-1 text-[15px] font-semibold text-[#e5c354]">
                    {pinnedBook && matchingOpp && matchingOpp.vwapRate > 0
                      ? formatPct(
                          ((pinnedBook.marketRatio - matchingOpp.vwapRate) /
                            matchingOpp.vwapRate) *
                            100
                        )
                      : '0.0%'}
                  </div>
                </div>
                <div className="rounded-[8px] border border-[#1e1e22] bg-white/[0.02] px-3 py-2.5">
                  <div className="text-[11px] text-[#71717a]">Top-3 Book Depth</div>
                  <div className="mono mt-1 text-[15px] font-semibold text-[#34d399]">
                    {formatInt(
                      (pinnedBook?.available ?? [])
                        .slice(0, 3)
                        .reduce((acc, t) => acc + Math.max(0, t.stock), 0)
                    )}{' '}
                    units
                  </div>
                </div>
              </div>
            </CardContent>
          </Card>
        </div>
      )}

      {/* Tab 1.2: Order Book Tiers */}
      {activeTab === 'orderbook' && (
        <div className="flex flex-col gap-4">
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-[9px] border border-[#27272a] bg-[#141417] px-3.5 py-2.5">
            <div className="flex items-center gap-2.5">
              <Badge variant="gold">POE 2 TOOLTIP MIRROR</Badge>
              <span className="text-[12px] text-[#a1a1aa]">
                Exact ratio ladder parsed from the Alt-hover Market Ratio tooltip.
              </span>
            </div>
            <Switch
              checked={flagBaitInBook}
              onCheckedChange={setFlagBaitInBook}
              label="Flag Bait-Wall Tiers"
            />
          </div>

          <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
            {/* Available Trades */}
            <Card>
              <CardHeader>
                <div>
                  <CardTitle>
                    Available Trades <Badge variant="emerald">Instant Taker</Badge>
                  </CardTitle>
                  <CardDescription>
                    Orders resting on the opposite side of the book.
                  </CardDescription>
                </div>
              </CardHeader>
              <div className="overflow-x-auto">
                <table className="w-full border-collapse text-left">
                  <thead>
                    <tr className="border-b border-[#27272a] bg-white/[0.015] text-[11px] font-semibold uppercase tracking-wider text-[#71717a]">
                      <th className="px-3.5 py-2.5">Want : Have</th>
                      <th className="px-3.5 py-2.5">Unit Rate</th>
                      <th className="px-3.5 py-2.5">Stock</th>
                      <th className="px-3.5 py-2.5">Depth</th>
                      <th className="px-3.5 py-2.5">Signal</th>
                    </tr>
                  </thead>
                  <tbody>
                    {(pinnedBook?.available ?? []).map((tier, idx) => {
                      const pct = Math.min(100, Math.round((tier.stock / maxAvailStock) * 100));
                      const isBait =
                        flagBaitInBook &&
                        idx === 0 &&
                        (tier.stock <= 20 || pct <= 12) &&
                        (pinnedBook?.available.length ?? 0) > 1;
                      return (
                        <tr
                          key={`av-${idx}`}
                          className="border-b border-[#1e1e22] text-[12.5px] last:border-none hover:bg-white/[0.02]"
                        >
                          <td className="mono px-3.5 py-2.5 font-medium text-[#fafafa]">
                            {formatNumber(tier.left, 2)} : {formatNumber(tier.right, 2)}
                          </td>
                          <td className="mono px-3.5 py-2.5 text-[#a1a1aa]">
                            {formatNumber(tierRate(tier), 3)}
                          </td>
                          <td className="mono px-3.5 py-2.5 text-[#fafafa]">
                            {formatInt(tier.stock)}
                          </td>
                          <td className="px-3.5 py-2.5">
                            <div className="h-1.5 w-20 overflow-hidden rounded-full bg-[#1f1f24]">
                              <div
                                className={`h-full rounded-full ${
                                  isBait ? 'bg-[#f43f5e]' : 'bg-[#10b981]'
                                }`}
                                style={{ width: `${Math.max(4, pct)}%` }}
                              />
                            </div>
                          </td>
                          <td className="px-3.5 py-2.5">
                            {isBait ? (
                              <Badge variant="rose">Bait Wall</Badge>
                            ) : idx === 0 || (idx === 1 && flagBaitInBook) ? (
                              <Badge variant="emerald">Best Real</Badge>
                            ) : tier.is_tail || tier.isTail ? (
                              <Badge variant="zinc">Tail</Badge>
                            ) : (
                              <Badge variant="zinc">Depth</Badge>
                            )}
                          </td>
                        </tr>
                      );
                    })}
                    {(pinnedBook?.available.length ?? 0) === 0 && (
                      <tr>
                        <td colSpan={5} className="px-4 py-8 text-center text-[#71717a]">
                          No available trade tiers captured yet.
                        </td>
                      </tr>
                    )}
                  </tbody>
                </table>
              </div>
            </Card>

            {/* Competing Trades */}
            <Card>
              <CardHeader>
                <div>
                  <CardTitle>
                    Competing Trades <Badge variant="gold">Maker Queue</Badge>
                  </CardTitle>
                  <CardDescription>
                    Orders competing with your limit placement in the exchange queue.
                  </CardDescription>
                </div>
              </CardHeader>
              <div className="overflow-x-auto">
                <table className="w-full border-collapse text-left">
                  <thead>
                    <tr className="border-b border-[#27272a] bg-white/[0.015] text-[11px] font-semibold uppercase tracking-wider text-[#71717a]">
                      <th className="px-3.5 py-2.5">Want : Have</th>
                      <th className="px-3.5 py-2.5">Unit Rate</th>
                      <th className="px-3.5 py-2.5">Queue Vol</th>
                      <th className="px-3.5 py-2.5">Depth</th>
                      <th className="px-3.5 py-2.5">Position</th>
                    </tr>
                  </thead>
                  <tbody>
                    {(pinnedBook?.competing ?? []).map((tier, idx) => {
                      const pct = Math.min(100, Math.round((tier.stock / maxCompStock) * 100));
                      const isDeep = tier.stock >= 500;
                      return (
                        <tr
                          key={`cp-${idx}`}
                          className="border-b border-[#1e1e22] text-[12.5px] last:border-none hover:bg-white/[0.02]"
                        >
                          <td className="mono px-3.5 py-2.5 font-medium text-[#fafafa]">
                            {formatNumber(tier.left, 2)} : {formatNumber(tier.right, 2)}
                          </td>
                          <td className="mono px-3.5 py-2.5 text-[#a1a1aa]">
                            {formatNumber(tierRate(tier), 3)}
                          </td>
                          <td className="mono px-3.5 py-2.5 text-[#fafafa]">
                            {formatInt(tier.stock)}
                          </td>
                          <td className="px-3.5 py-2.5">
                            <div className="h-1.5 w-20 overflow-hidden rounded-full bg-[#1f1f24]">
                              <div
                                className="h-full rounded-full bg-[#d4af37]"
                                style={{ width: `${Math.max(4, pct)}%` }}
                              />
                            </div>
                          </td>
                          <td className="px-3.5 py-2.5">
                            {idx === 0 ? (
                              <Badge variant="gold">Undercut Target</Badge>
                            ) : isDeep ? (
                              <Badge variant="amber">Deep Wall</Badge>
                            ) : (
                              <Badge variant="zinc">Queue #{idx + 1}</Badge>
                            )}
                          </td>
                        </tr>
                      );
                    })}
                    {(pinnedBook?.competing.length ?? 0) === 0 && (
                      <tr>
                        <td colSpan={5} className="px-4 py-8 text-center text-[#71717a]">
                          No competing queue tiers captured yet.
                        </td>
                      </tr>
                    )}
                  </tbody>
                </table>
              </div>
            </Card>
          </div>
        </div>
      )}

      {/* Tab 1.3: Scan History */}
      {activeTab === 'history' && (
        <Card>
          <CardHeader>
            <div>
              <CardTitle>Recent Pinned Alt Scans</CardTitle>
              <CardDescription>
                Every Alt-hover capture stays persisted locally so you can re-pin any pair without re-scanning in-game.
              </CardDescription>
            </div>
            <Button size="sm" onClick={handleExportCsv}>
              <Download className="h-3.5 w-3.5" />
              Export CSV
            </Button>
          </CardHeader>
          <div className="overflow-x-auto">
            <table className="w-full border-collapse text-left">
              <thead>
                <tr className="border-b border-[#27272a] bg-white/[0.015] text-[11px] font-semibold uppercase tracking-wider text-[#71717a]">
                  <th className="px-4 py-2.5">Captured</th>
                  <th className="px-4 py-2.5">Pair</th>
                  <th className="px-4 py-2.5">Source</th>
                  <th className="px-4 py-2.5">Market Ratio</th>
                  <th className="px-4 py-2.5">Tiers</th>
                  <th className="px-4 py-2.5 text-right">Action</th>
                </tr>
              </thead>
              <tbody>
                {scanHistory.map((item) => {
                  const isPinned = pinnedBook?.id === item.id;
                  const hName = formatAssetName(item.haveAsset, item.haveName);
                  const wName = formatAssetName(item.wantAsset, item.wantName);
                  return (
                    <tr
                      key={item.id}
                      className="border-b border-[#1e1e22] text-[12.5px] last:border-none hover:bg-white/[0.02]"
                    >
                      <td className="mono px-4 py-2.5 text-[#a1a1aa]">
                        {formatAge(item.timestampMs, nowMs)}
                      </td>
                      <td className="px-4 py-2.5">
                        <div className="flex items-center gap-2">
                          <CurrencyIcon assetId={item.haveAsset} displayName={hName} size="sm" />
                          <span className="font-medium text-[#fafafa]">
                            {hName} &rarr; {wName}
                          </span>
                        </div>
                      </td>
                      <td className="px-4 py-2.5">
                        <Badge variant={item.isLive ? 'emerald' : 'amber'}>
                          {item.isLive ? 'LIVE ALT' : 'CACHED'}
                        </Badge>
                      </td>
                      <td className="mono px-4 py-2.5 text-[#fafafa]">
                        {formatNumber(item.marketRatio, 3)}
                      </td>
                      <td className="mono px-4 py-2.5 text-[#a1a1aa]">
                        {item.available.length}A / {item.competing.length}C
                      </td>
                      <td className="px-4 py-2.5 text-right">
                        <Button
                          size="sm"
                          variant={isPinned ? 'gold' : 'default'}
                          disabled={isPinned}
                          onClick={() => void onPinBook(item.id)}
                        >
                          <Pin className="h-3 w-3" />
                          {isPinned ? 'Pinned' : 'Re-pin'}
                        </Button>
                      </td>
                    </tr>
                  );
                })}
                {scanHistory.length === 0 && (
                  <tr>
                    <td colSpan={6} className="px-4 py-8 text-center text-[#71717a]">
                      No live scans recorded yet. Hold Alt over PoE 2&apos;s Market Ratio tooltip to capture one.
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        </Card>
      )}

      {/* Tab 1.4: AI Advisor */}
      {activeTab === 'advisor' && (
        <Card className="flex flex-col">
          <CardHeader className="flex-wrap">
            <div>
              <CardTitle>
                <Bot className="h-4 w-4 text-[#d4af37]" />
                <span>Hideout Warrior AI Advisor</span>
              </CardTitle>
              <CardDescription>
                Grounded in your live Alt-scanned order books, 10 exchange slots, and multi-asset wallet.
              </CardDescription>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <Badge variant="gold">
                {formatProviderHost(config.aiBaseUrl, config.aiProtocol)} &middot;{' '}
                {config.aiModel || 'Not Selected'}
              </Badge>
              <Badge variant={config.aiToolMode === 'auto' ? 'indigo' : 'emerald'}>
                {config.aiToolMode === 'auto' ? 'Tool Calling (Auto)' : 'Snapshot Context'}
              </Badge>
            </div>
          </CardHeader>

          <CardContent className="flex flex-col gap-3.5">
            {!isTauri() && !config.allowBrowserAiChat && (
              <div className="rounded-[9px] border border-[#f59e0b]/30 bg-[#f59e0b]/10 px-3.5 py-2.5 text-[12px] text-[#fbbf24]">
                Browser WebUI AI Chat is locked by default. Enable{' '}
                <strong>Allow Browser AI Chat</strong> in <strong>Settings &rarr; AI &amp; MCP</strong>{' '}
                to chat remotely over Tailscale.
              </div>
            )}

            {/* Quick Prompt Chips */}
            <div className="flex flex-wrap gap-2">
              {QUICK_PROMPTS.map((prompt) => (
                <button
                  key={prompt}
                  type="button"
                  disabled={chatLoading}
                  onClick={() => void handleSendPrompt(prompt)}
                  className="rounded-full border border-[#27272a] bg-[#141417] px-3 py-1 text-[11.5px] text-[#a1a1aa] transition-colors hover:border-[#d4af37]/40 hover:text-[#f6e08b] cursor-pointer disabled:opacity-45"
                >
                  {prompt}
                </button>
              ))}
            </div>

            {/* Chat Feed */}
            <div className="flex h-[340px] flex-col gap-3 overflow-y-auto rounded-[10px] border border-[#27272a] bg-[#0c0c0e] p-4">
              {messages.map((msg) => {
                const isUser = msg.role === 'user';
                return (
                  <div
                    key={msg.id}
                    className={`flex flex-col gap-1 ${isUser ? 'items-end' : 'items-start'}`}
                  >
                    <div
                      className={`max-w-[85%] rounded-[10px] border px-3.5 py-2.5 text-[12.5px] leading-relaxed whitespace-pre-wrap ${
                        isUser
                          ? 'border-[#d4af37]/35 bg-[#d4af37]/12 text-[#fafafa]'
                          : 'border-[#27272a] bg-[#141417] text-[#e4e4e7]'
                      }`}
                    >
                      {msg.content}
                    </div>
                    <div className="mono flex items-center gap-2 px-1 text-[10px] text-[#71717a]">
                      <span>{formatTimeShort(msg.timestampMs)}</span>
                      {!isUser && msg.modeUsed && <span>&middot; {msg.modeUsed}</span>}
                    </div>
                  </div>
                );
              })}
              {chatLoading && (
                <div className="flex items-center gap-2 text-[12px] text-[#a1a1aa]">
                  <RefreshCw className="h-3.5 w-3.5 animate-spin text-[#d4af37]" />
                  <span>Querying live market snapshot &amp; wallet context...</span>
                </div>
              )}
              <div ref={chatBottomRef} />
            </div>

            {/* Input Bar */}
            <form
              className="flex items-center gap-2"
              onSubmit={(e) => {
                e.preventDefault();
                void handleSendPrompt();
              }}
            >
              <Input
                value={chatInput}
                onChange={(e) => setChatInput(e.target.value)}
                placeholder="Ask about your pinned pair, 10 slots, gold efficiency, or multi-hop flips..."
                disabled={chatLoading}
              />
              <Button variant="gold" type="submit" disabled={chatLoading || !chatInput.trim()}>
                <Send className="h-3.5 w-3.5" />
                Send
              </Button>
            </form>
          </CardContent>
        </Card>
      )}
    </div>
  );
}
