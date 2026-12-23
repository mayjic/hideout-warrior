import { useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  Copy,
  Download,
  Pin,
  RefreshCw,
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
  Select,
  Switch,
  Tabs,
} from '@/components/ui';
import { AiAdvisorChat } from '@/components/AiAdvisorChat';
import { CurrencyIcon } from '@/components/CurrencyIcon';
import { api } from '@/lib/api';
import {
  copyToClipboard,
  formatAge,
  formatAssetName,
  formatInt,
  formatNumber,
  formatPct,
  formatSigned,
} from '@/lib/format';
import type {
  AppConfig,
  CurrencyCatalogItem,
  FlipPathway,
  FlipStrategy,
  LiveOrderBook,
  MarketPair,
  TierPayload,
  TradePlan,
  WalletBridgeRow,
  WalletBridgeSnapshot,
  WalletSummary,
} from '@/types';

export interface LivePathwayPageProps {
  pinnedBook: LiveOrderBook | null;
  pathways: FlipPathway[];
  tradePlan?: TradePlan | null;
  scanHistory: LiveOrderBook[];
  opportunities: MarketPair[];
  wallet: WalletSummary;
  currencyCatalog: CurrencyCatalogItem[];
  walletBridge: WalletBridgeSnapshot;
  config: AppConfig;
  mcpChatReady: boolean;
  onRescan: () => Promise<void>;
  onPinBook: (bookId: string) => Promise<void>;
  onChangeStrategy: (strategy: FlipStrategy) => Promise<void>;
  onWalletUpdated: (wallet: WalletSummary) => void;
  onToggleHudSticky: (sticky: boolean) => Promise<void>;
  onWalletBridge: (action: 'toggle' | 'arm' | 'cancel', assetId?: string) => Promise<void>;
  onNotify: (msg: string, tone?: 'gold' | 'emerald' | 'rose' | 'zinc') => void;
}

function BridgeStat({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-[8px] border border-[#1e1e22] bg-white/[0.02] px-2.5 py-1.5">
      <div className="text-[10.5px] text-[#71717a]">{label}</div>
      <div className="mono mt-0.5 text-[12.5px] font-semibold text-[#fafafa]">{value}</div>
    </div>
  );
}

type LiveTab = 'execution' | 'orderbook' | 'history' | 'advisor';

function tierRate(t: TierPayload): number {
  if (t.left <= 0) return 0;
  return t.right / t.left;
}

export function LivePathwayPage({
  pinnedBook,
  pathways,
  tradePlan,
  scanHistory,
  opportunities,
  wallet,
  currencyCatalog,
  walletBridge,
  config,
  mcpChatReady,
  onRescan,
  onPinBook,
  onChangeStrategy,
  onWalletUpdated,
  onToggleHudSticky,
  onWalletBridge,
  onNotify,
}: LivePathwayPageProps) {
  const [activeTab, setActiveTab] = useState<LiveTab>('execution');
  const [nowMs, setNowMs] = useState<number>(() => Date.now());
  const [rescanning, setRescanning] = useState(false);
  const [loggingTrade, setLoggingTrade] = useState(false);
  const [flagBaitInBook, setFlagBaitInBook] = useState(true);

  useEffect(() => {
    if (!mcpChatReady && activeTab === 'advisor') {
      setActiveTab('execution');
    }
  }, [mcpChatReady, activeTab]);

  useEffect(() => {
    const id = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, []);

  const takerPath = useMemo(
    () => pathways.find((p) => p.mode.toUpperCase() === 'TAKER') ?? pathways[0] ?? null,
    [pathways]
  );
  const makerPath = useMemo(
    () => pathways.find((p) => p.mode.toUpperCase() === 'MAKER') ?? pathways[1] ?? null,
    [pathways]
  );

  const recommendedMode = useMemo(() => {
    const eligible = (path: FlipPathway | null) => path && (config.goldCap == null || path.totalGold <= config.goldCap);
    if (!eligible(makerPath) && !eligible(takerPath)) return null;
    if (!eligible(makerPath)) return 'TAKER';
    if (!eligible(takerPath)) return 'MAKER';
    if (makerPath && takerPath) {
      return makerPath.profitPer10kGold >= takerPath.profitPer10kGold ? 'MAKER' : 'TAKER';
    }
    return makerPath ? 'MAKER' : 'TAKER';
  }, [makerPath, takerPath, config.goldCap]);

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

  const bridgeTtlMs = Math.max(1, config.bridgeProofTtlMinutes ?? 5) * 60_000;
  const selectedBridgeIds = useMemo(
    () => new Set(walletBridge.selectedAssetIds.map((id) => id.toLowerCase())),
    [walletBridge.selectedAssetIds]
  );
  const fundingOptions = useMemo(() => {
    const input = (pinnedBook?.haveAsset ?? '').toLowerCase();
    return wallet.balances.filter(
      (b) => b.freeQty >= 1 && b.assetId.toLowerCase() !== input
    );
  }, [wallet.balances, pinnedBook?.haveAsset]);
  const proofState = (row: WalletBridgeRow) => {
    if (row.proofAtMs === null) {
      return { label: 'Unverified', variant: 'zinc' as const, stale: false };
    }
    const age = nowMs - row.proofAtMs;
    if (age >= 0 && age < bridgeTtlMs) {
      return { label: 'Proven', variant: 'emerald' as const, stale: false };
    }
    const mins = Math.max(0, Math.floor(age / 60_000));
    return { label: `Stale · ${mins}m ago`, variant: 'amber' as const, stale: true };
  };
  const canArmBridge =
    Boolean(pinnedBook) &&
    walletBridge.selectedAssetIds.length === 1 &&
    walletBridge.rows.some((row) => row.source !== null || row.proofAtMs !== null);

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

  const catalogByKey = useMemo(() => {
    const map = new Map<string, CurrencyCatalogItem>();
    for (const item of currencyCatalog) {
      map.set(item.assetId.toLowerCase(), item);
      map.set(item.displayName.toLowerCase(), item);
    }
    return map;
  }, [currencyCatalog]);

  const haveLabel = pinnedBook
    ? formatAssetName(
        pinnedBook.haveAsset,
        pinnedBook.haveName ?? catalogByKey.get(pinnedBook.haveAsset.toLowerCase())?.displayName
      )
    : 'No Pair Pinned';
  const wantLabel = pinnedBook
    ? formatAssetName(
        pinnedBook.wantAsset,
        pinnedBook.wantName ?? catalogByKey.get(pinnedBook.wantAsset.toLowerCase())?.displayName
      )
    : 'Hold Alt over Market Ratio';

  const haveIconUrl =
    pinnedBook?.haveIconUrl ??
    catalogByKey.get(pinnedBook?.haveAsset.toLowerCase() ?? '')?.iconUrl ??
    matchingOpp?.quoteIconUrl ??
    null;
  const wantIconUrl =
    pinnedBook?.wantIconUrl ??
    catalogByKey.get(pinnedBook?.wantAsset.toLowerCase() ?? '')?.iconUrl ??
    matchingOpp?.baseIconUrl ??
    null;

  const heldHaveQty = useMemo(() => {
    if (!pinnedBook) return 0;
    const key = pinnedBook.haveAsset.toLowerCase();
    const match = wallet.balances.find(
      (b) => b.assetId.toLowerCase() === key || b.displayName.toLowerCase() === haveLabel.toLowerCase()
    );
    return match?.freeQty ?? 0;
  }, [haveLabel, pinnedBook, wallet.balances]);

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
                <CurrencyIcon assetId={pinnedBook.haveAsset} displayName={haveLabel} iconUrl={haveIconUrl} />
                <ArrowRight className="h-3.5 w-3.5 text-[#d4af37]" />
                <CurrencyIcon assetId={pinnedBook.wantAsset} displayName={wantLabel} iconUrl={wantIconUrl} />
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
              {pinnedBook && (
                <>
                  <span>&middot;</span>
                  <span className="mono text-[#e5c354]">
                    Wallet: {formatNumber(heldHaveQty, 1)} {haveLabel}
                    {heldHaveQty <= 0 ? ' (100 preview)' : ''}
                  </span>
                </>
              )}
            </div>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-3.5">
          <Select
            value={config.flipStrategy ?? 'fast_undercut'}
            onChange={(e) => void onChangeStrategy(e.target.value as FlipStrategy)}
            aria-label="Flip Strategy"
          >
            <option value="fast_undercut">Fast Undercut</option>
            <option value="match_top">Match Top Book</option>
            <option value="patient_wall">Patient Wall-Beat</option>
            <option value="instant_sweep">Instant Sweep</option>
          </Select>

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
          ...(mcpChatReady
            ? [
                {
                  id: 'advisor' as const,
                  label: 'AI Advisor',
                  icon: <Sparkles className="h-3.5 w-3.5" />,
                },
              ]
            : []),
        ]}
      />

      {/* Tab 1.1: Pathway & Execution */}
      {activeTab === 'execution' && (
        <div className="flex flex-col gap-4">
          {tradePlan && (
            <div className="flex flex-col gap-2.5 rounded-[10px] border border-[#d4af37]/35 bg-[#111113] px-4 py-3.5">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="flex flex-wrap items-center gap-2">
                  <Badge
                    variant={
                      tradePlan.verdict === 'FLIP'
                        ? 'emerald'
                        : tradePlan.verdict === 'TIGHT'
                          ? 'gold'
                          : (tradePlan.verdict === 'NO_BUDGET' || tradePlan.verdict === 'NO_GOLD')
                            ? 'amber'
                            : 'rose'
                    }
                  >
                    {tradePlan.verdict}
                  </Badge>
                  <span className="text-[13px] font-semibold text-[#fafafa]">
                    {tradePlan.verdictReason} · {formatInt(tradePlan.totalGold)} gold estimated
                  </span>
                  {tradePlan.skippedThinSell && (
                    <Badge variant="amber">Thin Wall Skipped</Badge>
                  )}
                  <span className="mono text-[11.5px] text-[#a1a1aa]">
                    {tradePlan.verdict === 'NO_GOLD' ? '· Not executable' : `· Net ${formatSigned(tradePlan.budgetProfitQuote, ` ${tradePlan.quoteName}`, 1)} (${formatPct(tradePlan.roiPct)})`}
                  </span>
                </div>
                {pinnedBook && recommendedMode && tradePlan.verdict !== 'NO_GOLD' && (makerPath || takerPath) && (
                  <Button
                    size="sm"
                    variant="gold"
                    disabled={loggingTrade}
                    onClick={async () => {
                      const activeP = recommendedMode === 'MAKER' ? makerPath ?? takerPath : takerPath ?? makerPath;
                      const leg = activeP?.legs[0];
                      if (!leg) return;
                      setLoggingTrade(true);
                      try {
                        const updated = await api.logManualTrade({
                          spentAsset: leg.fromAsset,
                          spentName: haveLabel,
                          spentQty: leg.haveQty,
                          receivedAsset: leg.toAsset,
                          receivedName: wantLabel,
                          receivedQty: leg.wantQty,
                          note: `Live Pathway (${tradePlan.strategyLabel})`,
                        });
                        onWalletUpdated(updated);
                        onNotify(`Logged ${leg.haveQty} ${haveLabel} → ${leg.wantQty} ${wantLabel} to Ledger.`, 'emerald');
                      } catch (err) {
                        onNotify(err instanceof Error ? err.message : 'Failed to log trade', 'rose');
                      } finally {
                        setLoggingTrade(false);
                      }
                    }}
                  >
                    {loggingTrade ? 'Logging...' : 'Log Trade to Ledger'}
                  </Button>
                )}
              </div>

              <div className="flex flex-col gap-1.5">
                {tradePlan.step0Text && (
                  <div className="mono flex items-center gap-2 rounded-[7px] border border-[#f59e0b]/30 bg-[#f59e0b]/10 px-3 py-1.5 text-[11.5px] text-[#fbbf24]">
                    <Badge variant="amber">STEP 0 · CONVERT</Badge>
                    <span>{tradePlan.step0Text}</span>
                  </div>
                )}
                <div className="mono flex items-center gap-2 rounded-[7px] border border-[#1e1e22] bg-[#0c0c0e] px-3 py-1.5 text-[11.5px] text-[#e4e4e7]">
                  <Badge variant="gold">STEP 1</Badge>
                  <span>{tradePlan.step1Text}</span>
                </div>
                <div className="mono flex items-center gap-2 rounded-[7px] border border-[#1e1e22] bg-[#0c0c0e] px-3 py-1.5 text-[11.5px] text-[#e4e4e7]">
                  <Badge variant="emerald">STEP 2</Badge>
                  <span>{tradePlan.step2Text}</span>
                </div>
              </div>
            </div>
          )}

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
              const exceedsGoldCap = path != null && config.goldCap != null && path.totalGold > config.goldCap;
              const leg = path?.legs[0];
              const wantQty = leg?.wantQty ?? Math.round(path?.outputQty ?? 0);
              const haveQty = leg?.haveQty ?? Math.round(path?.inputQty ?? 0);
              const wantUnit =
                leg?.toAsset && pinnedBook && leg.toAsset === pinnedBook.wantAsset
                  ? wantLabel
                  : formatAssetName(leg?.toAsset ?? pinnedBook?.wantAsset ?? '', catalogByKey.get(leg?.toAsset?.toLowerCase() ?? '')?.displayName);
              const haveUnit =
                leg?.fromAsset && pinnedBook && leg.fromAsset === pinnedBook.haveAsset
                  ? haveLabel
                  : formatAssetName(leg?.fromAsset ?? pinnedBook?.haveAsset ?? '', catalogByKey.get(leg?.fromAsset?.toLowerCase() ?? '')?.displayName);

              return (
                <Card key={kind} variant={isRec ? 'gold' : 'elevated'}>
                  <CardHeader>
                    <div>
                      <CardTitle>
                        <span>{title}</span>
                        {isRec && <Badge variant="gold">OPTIMAL</Badge>}
                        {leg?.baitWallWarning && <Badge variant="rose">BAIT SKIP</Badge>}
                        {exceedsGoldCap && <Badge variant="amber">OVER GOLD CAP</Badge>}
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
                {(() => {
                  const rawLive = pinnedBook?.marketRatio ?? 0;
                  const refRate = matchingOpp?.vwapRate ?? 0;
                  const alignedLive =
                    rawLive > 0 &&
                    refRate > 0 &&
                    ((rawLive < 1 && refRate > 1) || (rawLive > 1 && refRate < 1))
                      ? 1 / rawLive
                      : rawLive;
                  const driftPct =
                    alignedLive > 0 && refRate > 0
                      ? ((alignedLive - refRate) / refRate) * 100
                      : 0;
                  return (
                    <>
                      <div className="rounded-[8px] border border-[#1e1e22] bg-white/[0.02] px-3 py-2.5">
                        <div className="text-[11px] text-[#71717a]">LIVE Alt Ratio</div>
                        <div className="mono mt-1 text-[15px] font-semibold text-[#fafafa]">
                          {pinnedBook ? formatNumber(alignedLive, 3) : '—'}
                        </div>
                      </div>
                      <div className="rounded-[8px] border border-[#1e1e22] bg-white/[0.02] px-3 py-2.5">
                        <div className="text-[11px] text-[#71717a]">GGG 1h VWAP</div>
                        <div className="mono mt-1 text-[15px] font-semibold text-[#a1a1aa]">
                          {matchingOpp ? formatNumber(refRate, 3) : '—'}
                        </div>
                      </div>
                      <div className="rounded-[8px] border border-[#1e1e22] bg-white/[0.02] px-3 py-2.5">
                        <div className="text-[11px] text-[#71717a]">LIVE vs GGG 1h Drift</div>
                        <div className="mono mt-1 text-[15px] font-semibold text-[#e5c354]">
                          {alignedLive > 0 && refRate > 0 ? formatPct(driftPct) : '0.0%'}
                        </div>
                      </div>
                    </>
                  );
                })()}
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
          <Card>
            <CardHeader>
              <div>
                <CardTitle>Wallet Bridge Funding</CardTitle>
                <CardDescription>
                  Fund the pinned input from another held currency. Estimates use one direct market
                  conversion; a verified Alt quote replaces the estimate for that bridge only.
                </CardDescription>
              </div>
              <Badge variant={walletBridge.armed ? 'gold' : 'zinc'} dot>
                {walletBridge.armed ? 'ARMED' : 'IDLE'}
              </Badge>
            </CardHeader>
            <CardContent>
              {!pinnedBook ? (
                <p className="text-[12.5px] text-[#a1a1aa]">
                  Pin a live target to compare bridge funding.
                </p>
              ) : (
                <div className="flex flex-col gap-3">
                  <div className="flex flex-wrap gap-x-4 gap-y-2">
                    {fundingOptions.map((asset) => (
                      <label
                        key={asset.assetId}
                        className="flex cursor-pointer items-center gap-1.5 text-[12px] text-[#a1a1aa]"
                      >
                        <input
                          type="checkbox"
                          className="h-3.5 w-3.5 accent-[#d4af37]"
                          checked={selectedBridgeIds.has(asset.assetId.toLowerCase())}
                          onChange={() => void onWalletBridge('toggle', asset.assetId)}
                        />
                        <span className="text-[#fafafa]">{asset.displayName}</span>
                        <span className="mono text-[11px] text-[#71717a]">
                          {formatInt(asset.freeQty)}
                        </span>
                      </label>
                    ))}
                    {fundingOptions.length === 0 && (
                      <span className="text-[12px] text-[#71717a]">
                        No free-balance currency other than the pinned input.
                      </span>
                    )}
                  </div>

                  {walletBridge.rows.map((row) => {
                    const proof = proofState(row);
                    return (
                      <div
                        key={`${row.fromAsset}:${row.toAsset}`}
                        className="rounded-[9px] border border-[#27272a] bg-[#111113] px-3 py-2.5"
                      >
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <div className="flex flex-wrap items-center gap-2 text-[12.5px]">
                            <span className="font-semibold text-[#fafafa]">{row.fromName}</span>
                            <ArrowRight className="h-3 w-3 text-[#71717a]" />
                            <span className="font-semibold text-[#fafafa]">{row.toName}</span>
                            <Badge variant={proof.variant}>{proof.label}</Badge>
                            {row.source && <Badge variant="zinc">{row.source}</Badge>}
                          </div>
                          <span className="mono text-[11.5px] text-[#a1a1aa]">
                            +{formatInt(row.budgetAdded)} {row.toName}
                            {row.bridgeGold > 0 ? ` · ${formatInt(row.bridgeGold)} gold` : ''}
                          </span>
                        </div>
                        <div className="mt-1.5 grid grid-cols-2 gap-2 lg:grid-cols-3">
                          <BridgeStat
                            label="Baseline flip profit"
                            value={
                              proof.stale
                                ? '—'
                                : formatSigned(row.baselineProfit, ` ${row.toName}`, 2)
                            }
                          />
                          <BridgeStat
                            label="Funded flip profit"
                            value={
                              proof.stale
                                ? '—'
                                : formatSigned(row.fundedProfit, ` ${row.toName}`, 2)
                            }
                          />
                          <BridgeStat
                            label="Additional flip profit"
                            value={
                              proof.stale || row.incrementalProfit <= 0
                                ? 'No improvement'
                                : formatSigned(row.incrementalProfit, ` ${row.toName}`, 2)
                            }
                          />
                        </div>
                        {row.message && (
                          <p className="mt-1.5 text-[11.5px] text-[#fbbf24]">{row.message}</p>
                        )}
                      </div>
                    );
                  })}

                  <div className="flex flex-wrap items-center gap-2">
                    <Button
                      size="sm"
                      variant="gold"
                      disabled={!canArmBridge}
                      onClick={() => void onWalletBridge('arm')}
                    >
                      Verify Bridge
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={!walletBridge.armed}
                      onClick={() => void onWalletBridge('cancel')}
                    >
                      Cancel
                    </Button>
                    {walletBridge.armed && (
                      <span className="text-[12px] text-[#e5c354]">
                        Hold Alt over Market Ratio for this bridge.
                      </span>
                    )}
                  </div>
                </div>
              )}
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
                          <CurrencyIcon
                            assetId={item.haveAsset}
                            displayName={hName}
                            iconUrl={item.haveIconUrl ?? catalogByKey.get(item.haveAsset.toLowerCase())?.iconUrl}
                            size="sm"
                          />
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

      {/* Tab 1.4: AI Advisor (only when MCP + compat provider configured) */}
      {activeTab === 'advisor' && mcpChatReady && (
        <AiAdvisorChat config={config} onNotify={onNotify} />
      )}
    </div>
  );
}
