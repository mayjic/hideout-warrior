import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Database,
  Globe,
  Pin,
  RefreshCw,
  Send,
  ShieldCheck,
} from 'lucide-react';
import {
  Badge,
  Button,
  Card,
  CardContent,
  CardHeader,
  CardTitle,
  Input,
  Select,
  Switch,
  Tabs,
} from '@/components/ui';
import { CurrencyIcon } from '@/components/CurrencyIcon';
import { OpportunityDrawer } from '@/components/OpportunityDrawer';
import { PriceSparkline } from '@/components/PriceSparkline';
import { api } from '@/lib/api';
import { formatAge, formatInt, formatNumber, formatPct, formatSigned } from '@/lib/format';
import type { AppConfig, FlipStrategy, LeagueInfo, MarketPair, SourceHealth, StorageInfo, WalletSummary } from '@/types';

export interface MarketBoardPageProps {
  opportunities: MarketPair[];
  sourceHealth: SourceHealth[];
  availableLeagues: LeagueInfo[];
  wallet: WalletSummary;
  config: AppConfig;
  storage: StorageInfo;
  onRefreshFeeds: () => Promise<void>;
  onSelectLeague: (league: string) => Promise<void>;
  onPinMarketPair: (pairId: string) => Promise<void>;
  onSaveConfig: (next: AppConfig) => Promise<boolean>;
  onDiscordPosted: (messageId: string) => void;
  onNotify: (msg: string, tone?: 'gold' | 'emerald' | 'rose' | 'zinc') => void;
}

type MarketTab = 'opportunities' | 'health' | 'discord';
type SourceFilter = 'ALL' | 'LIVE' | 'GGG_1H' | 'SCOUT';
type SortKey = 'fit' | 'roi' | 'gold' | 'winrate' | 'cap';

function anchorWalletBalance(wallet: WalletSummary, currency: string): number | undefined {
  const aliases: Record<string, string[]> = {
    exalted: ['exalted', 'exalted_orb', 'exalted orb'],
    chaos: ['chaos', 'chaos_orb', 'chaos orb'],
    divine: ['divine', 'divine_orb', 'divine orb'],
  };
  const accepted = aliases[currency] ?? [currency.toLowerCase()];
  const balance = wallet.balances.find(
    (row) =>
      accepted.includes(row.assetId.toLowerCase()) ||
      accepted.includes(row.displayName.toLowerCase())
  );
  return balance ? Math.floor(balance.freeQty) : undefined;
}

function sourceBadge(source: string) {
  const s = source.toUpperCase();
  if (s === 'LIVE') return <Badge variant="emerald">LIVE</Badge>;
  if (s.includes('GGG')) return <Badge variant="amber">GGG 1h</Badge>;
  return <Badge variant="indigo">SCOUT</Badge>;
}

export function MarketBoardPage({
  opportunities,
  sourceHealth,
  availableLeagues,
  wallet,
  config,
  storage,
  onRefreshFeeds,
  onSelectLeague,
  onPinMarketPair,
  onSaveConfig,
  onDiscordPosted,
  onNotify,
}: MarketBoardPageProps) {
  const [activeTab, setActiveTab] = useState<MarketTab>('opportunities');
  const [search, setSearch] = useState('');
  const [sourceFilter, setSourceFilter] = useState<SourceFilter>('ALL');
  const [kindFilter, setKindFilter] = useState<'ALL' | 'spread' | 'multihop'>('ALL');
  const [hideBait, setHideBait] = useState(false);
  const [sortBy, setSortBy] = useState<SortKey>('fit');
  const [selectedPair, setSelectedPair] = useState<MarketPair | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [postingDiscord, setPostingDiscord] = useState(false);
  const [lastBoardPostMsg, setLastBoardPostMsg] = useState<string | null>(null);
  const [boardPreviews, setBoardPreviews] = useState<{ gggDataUrl: string; scoutDataUrl: string } | null>(null);
  const [loadingPreviews, setLoadingPreviews] = useState(false);

  const loadBoardPreviews = useCallback(async () => {
    setLoadingPreviews(true);
    try {
      const res = await api.getDiscordBoardPreviews();
      setBoardPreviews(res);
    } catch {
      // Keep previous preview if backend unavailable
    } finally {
      setLoadingPreviews(false);
    }
  }, []);

  useEffect(() => {
    if (activeTab === 'discord') {
      void loadBoardPreviews();
    }
  }, [activeTab, opportunities, config.league, loadBoardPreviews]);

  const maxHops = Math.min(5, Math.max(2, config.maxHops ?? 3));
  const budgetCurrency = config.budgetCurrency ?? 'exalted';
  const budgetAmount = config.budgetAmount ?? 100;
  const walletBudget = anchorWalletBalance(wallet, budgetCurrency);
  const walletTracked = wallet.balances.length > 0;
  const budgetFunded = !walletTracked || (walletBudget ?? 0) >= budgetAmount;

  const filteredOpps = useMemo(() => {
    const q = search.trim().toLowerCase();
    const list = opportunities.filter((item) => {
      if (hideBait && item.baitWall) return false;
      if (kindFilter !== 'ALL' && (item.kind ?? 'spread') !== kindFilter) return false;
      const hopCount = item.legs && item.legs.length > 0 ? item.legs.length : 2;
      if (hopCount > maxHops) return false;
      if (sourceFilter !== 'ALL') {
        const src = item.source.toUpperCase();
        if (sourceFilter === 'GGG_1H' && !src.includes('GGG')) return false;
        if (sourceFilter === 'LIVE' && src !== 'LIVE') return false;
        if (sourceFilter === 'SCOUT' && !src.includes('SCOUT')) return false;
      }
      if (q) {
        const hay = `${item.baseName} ${item.quoteName} ${item.baseAsset} ${item.quoteAsset}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });

    return [...list].sort((a, b) => {
      switch (sortBy) {
        case 'fit': {
          const aExecutable = a.executionPlan?.executable === true;
          const bExecutable = b.executionPlan?.executable === true;
          if (aExecutable !== bExecutable) return aExecutable ? -1 : 1;
          if (a.isHighRisk !== b.isHighRisk) return a.isHighRisk ? 1 : -1;
          return (b.executionPlan?.netRoiPct ?? 0) - (a.executionPlan?.netRoiPct ?? 0);
        }
        case 'gold':
          return (b.profitPer10kGold ?? 0) - (a.profitPer10kGold ?? 0);
        case 'winrate':
          return b.winratePct - a.winratePct;
        case 'cap':
          return (b.safeCapDiv ?? b.hourlyVolumeDiv) - (a.safeCapDiv ?? a.hourlyVolumeDiv);
        case 'roi':
        default:
          return b.spreadPct - a.spreadPct;
      }
    });
  }, [opportunities, search, sourceFilter, kindFilter, maxHops, hideBait, sortBy]);

  const volumeSurges = useMemo(
    () =>
      opportunities
        .filter((p) => (p.volRatio ?? 1) >= 1.3 || p.signals.includes('SURGE'))
        .slice(0, 4),
    [opportunities]
  );

  const dumpingWatch = useMemo(
    () =>
      opportunities
        .filter((p) => (p.slope24hPct ?? 0) <= -5.0 || p.signals.includes('DUMP'))
        .slice(0, 4),
    [opportunities]
  );

  const healthyCount = sourceHealth.filter((s) => s.status === 'LIVE' || s.status === 'CACHED').length;

  async function handleRefresh() {
    setRefreshing(true);
    try {
      await onRefreshFeeds();
    } finally {
      setRefreshing(false);
    }
  }

  async function handlePostBoardNow() {
    setPostingDiscord(true);
    try {
      const res = await api.postDiscordBoard();
      onDiscordPosted(res.messageId);
      setLastBoardPostMsg(`Edited in-place: Message #${res.messageId} (${res.status})`);
      onNotify(`Discord Market Board updated (#${res.messageId}).`, 'emerald');
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Failed to post Discord board';
      onNotify(msg, 'rose');
    } finally {
      setPostingDiscord(false);
    }
  }

  const topBoardRows = useMemo(() => opportunities.slice(0, 8), [opportunities]);

  return (
    <div className="flex flex-col gap-[18px]">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <Tabs<MarketTab>
          value={activeTab}
          onChange={setActiveTab}
          tabs={[
            { id: 'opportunities', label: 'Opportunities', count: filteredOpps.length },
            {
              id: 'health',
              label: 'Source Health',
              count: `${healthyCount}/${Math.max(sourceHealth.length, 2)} OK`,
            },
            { id: 'discord', label: 'Discord Board' },
          ]}
        />

        <div className="flex flex-wrap items-center gap-2">
          <Select
            value={config.league}
            onChange={(e) => void onSelectLeague(e.target.value)}
            aria-label="Select PoE 2 League"
          >
            {Array.from(
              new Set([config.league, ...availableLeagues.map((l) => l.name)].filter(Boolean))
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

          <Button
            variant="default"
            size="sm"
            disabled={refreshing}
            onClick={() => void handleRefresh()}
          >
            <RefreshCw className={`h-3.5 w-3.5 ${refreshing ? 'animate-spin' : ''}`} />
            {refreshing ? 'Refreshing...' : 'Refresh Feeds'}
          </Button>
        </div>
      </div>

      {/* Tab 3.1: Opportunities */}
      {activeTab === 'opportunities' && (
        <div className="flex flex-col gap-3.5">
          {/* Budget & Strategy Control Bar */}
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-[10px] border border-[#27272a] bg-[#111113] px-4 py-2.5">
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-[11.5px] font-semibold text-[#a1a1aa]">Budget</span>
              <Select
                value={config.budgetCurrency ?? 'exalted'}
                onChange={(e) =>
                  void onSaveConfig({ ...config, budgetCurrency: e.target.value })
                }
              >
                <option value="exalted">Exalted Orb</option>
                <option value="chaos">Chaos Orb</option>
                <option value="divine">Divine Orb</option>
              </Select>
              <Input
                mono
                type="number"
                min={1}
                step={1}
                value={config.budgetAmount ?? 100}
                onChange={(e) =>
                  void onSaveConfig({
                    ...config,
                    budgetAmount: Math.max(1, Math.round(Number(e.target.value) || 1)),
                  })
                }
                className="w-24"
              />
              <label className="text-[11.5px] text-[#a1a1aa]" htmlFor="gold-cap">Gold cap</label>
              <Input id="gold-cap" mono type="number" min={0} step={1} placeholder="Unlimited"
                value={config.goldCap ?? ''}
                onChange={(e) => void onSaveConfig({ ...config, goldCap: e.target.value === '' ? null : Math.max(0, Math.floor(Number(e.target.value) || 0)) })}
                className="w-28" />
              {[50, 100, 250].map((preset) => (
                <Button
                  key={preset}
                  size="sm"
                  variant={(config.budgetAmount ?? 100) === preset ? 'gold' : 'default'}
                  onClick={() => void onSaveConfig({ ...config, budgetAmount: preset })}
                >
                  {preset}
                </Button>
              ))}
              {walletTracked && (
                <span
                  className={`text-[11px] ${budgetFunded ? 'text-[#34d399]' : 'text-[#fbbf24]'}`}
                  title="Compares the selected budget with this currency's tracked free wallet balance"
                >
                  Wallet {formatInt(walletBudget ?? 0)} free
                  {!budgetFunded && ` · budget exceeds wallet by ${formatInt(budgetAmount - (walletBudget ?? 0))}`}
                </span>
              )}
              {!walletTracked && (
                <span className="text-[11px] text-[#71717a]">
                  Wallet not seeded · plans use the selected budget
                </span>
              )}
              {(() => {
                const anchors: Array<{ key: string; label: string; aliases: string[] }> = [
                  { key: 'exalted', label: 'Exalt', aliases: ['exalted', 'exalted_orb', 'exalted orb'] },
                  { key: 'chaos', label: 'Chaos', aliases: ['chaos', 'chaos_orb', 'chaos orb'] },
                  { key: 'divine', label: 'Divine', aliases: ['divine', 'divine_orb', 'divine orb'] },
                ];
                const held = anchors
                  .map((a) => {
                    const row = wallet.balances.find((b) => {
                      const id = b.assetId.toLowerCase();
                      const dn = b.displayName.toLowerCase();
                      return a.aliases.includes(id) || a.aliases.includes(dn);
                    });
                    return { ...a, qty: Math.floor(row?.freeQty ?? 0) };
                  })
                  .filter((a) => a.qty >= 1);
                if (held.length === 0) return null;
                return (
                  <div className="flex flex-wrap items-center gap-1.5 border-l border-[#27272a] pl-2.5">
                    <span className="text-[11px] text-[#71717a]">Wallet:</span>
                    {held.map((h) => (
                      <Button
                        key={h.key}
                        size="sm"
                        variant={
                          config.budgetCurrency === h.key &&
                          (config.budgetAmount ?? 0) === h.qty
                            ? 'emerald'
                            : 'default'
                        }
                        onClick={() =>
                          void onSaveConfig({
                            ...config,
                            budgetCurrency: h.key,
                            budgetAmount: h.qty,
                          })
                        }
                        title={`Set budget to your ${h.qty} free ${h.label} in wallet`}
                      >
                        Use {formatInt(h.qty)} {h.label}
                      </Button>
                    ))}
                  </div>
                );
              })()}
            </div>

            <div className="flex items-center gap-2">
              <span className="text-[11.5px] font-semibold text-[#a1a1aa]">Strategy</span>
              <Select
                value={config.flipStrategy ?? 'fast_undercut'}
                onChange={(e) =>
                  void onSaveConfig({ ...config, flipStrategy: e.target.value as FlipStrategy })
                }
              >
                <option value="fast_undercut">Fast Undercut (Queue #1)</option>
                <option value="match_top">Match Top Book</option>
                <option value="patient_wall">Patient Wall-Beat</option>
                <option value="instant_sweep">Instant Sweep</option>
              </Select>
            </div>
          </div>

          {/* Volume Surges & Dumping Watch */}
          {(volumeSurges.length > 0 || dumpingWatch.length > 0) && (
            <div className="grid grid-cols-1 gap-3 lg:grid-cols-2">
              <div className="rounded-[10px] border border-[#10b981]/25 bg-[#111113] px-3.5 py-2.5">
                <div className="mb-1.5 text-[11px] font-semibold uppercase tracking-wider text-[#34d399]">
                  Volume Surges
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {volumeSurges.length > 0 ? (
                    volumeSurges.map((p) => (
                      <button
                        key={p.id}
                        type="button"
                        onClick={() => setSelectedPair(p)}
                        className="mono rounded-[6px] border border-[#10b981]/30 bg-[#10b981]/10 px-2 py-1 text-[11px] text-[#a7f3d0] hover:bg-[#10b981]/20 cursor-pointer"
                      >
                        {p.baseName} ({formatNumber(p.volRatio ?? 1, 1)}x)
                      </button>
                    ))
                  ) : (
                    <span className="text-[11.5px] text-[#71717a]">No volume surges detected.</span>
                  )}
                </div>
              </div>

              <div className="rounded-[10px] border border-[#f43f5e]/25 bg-[#111113] px-3.5 py-2.5">
                <div className="mb-1.5 text-[11px] font-semibold uppercase tracking-wider text-[#fb7185]">
                  Dumping Watch (&gt;5% Drop)
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {dumpingWatch.length > 0 ? (
                    dumpingWatch.map((p) => (
                      <button
                        key={p.id}
                        type="button"
                        onClick={() => setSelectedPair(p)}
                        className="mono rounded-[6px] border border-[#f43f5e]/30 bg-[#f43f5e]/10 px-2 py-1 text-[11px] text-[#fecdd3] hover:bg-[#f43f5e]/20 cursor-pointer"
                      >
                        {p.baseName} ({formatPct(p.slope24hPct ?? 0)})
                      </button>
                    ))
                  ) : (
                    <span className="text-[11.5px] text-[#71717a]">No dumping alerts.</span>
                  )}
                </div>
              </div>
            </div>
          )}

        <Card>
          <CardHeader className="flex-wrap">
            <div className="flex flex-wrap items-center gap-2">
              <Input
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                placeholder="Filter currency pair..."
                className="w-[210px]"
              />
              <div className="flex items-center gap-1">
                {(
                  [
                    { id: 'ALL', label: 'All' },
                    { id: 'LIVE', label: 'LIVE' },
                    { id: 'GGG_1H', label: 'GGG 1h' },
                    { id: 'SCOUT', label: 'SCOUT' },
                  ] as const
                ).map((f) => (
                  <Button
                    key={f.id}
                    size="sm"
                    variant={sourceFilter === f.id ? 'gold' : 'default'}
                    onClick={() => setSourceFilter(f.id)}
                  >
                    {f.label}
                  </Button>
                ))}
              </div>
              <div className="flex items-center gap-1">
                {(
                  [
                    { id: 'ALL', label: 'All Kinds' },
                    { id: 'spread', label: 'Spread' },
                    { id: 'multihop', label: 'Multi-Hop' },
                  ] as const
                ).map((k) => (
                  <Button
                    key={k.id}
                    size="sm"
                    variant={kindFilter === k.id ? 'gold' : 'default'}
                    onClick={() => setKindFilter(k.id)}
                  >
                    {k.label}
                  </Button>
                ))}
              </div>
              <div className="flex items-center gap-1 border-l border-[#27272a] pl-2">
                <span className="text-[11px] font-medium text-[#71717a] mr-0.5">Hops:</span>
                {[2, 3, 4, 5].map((h) => (
                  <Button
                    key={h}
                    size="sm"
                    variant={maxHops === h ? 'gold' : 'default'}
                    onClick={() => void onSaveConfig({ ...config, maxHops: h })}
                    title={`Show routes up to ${h} hops`}
                  >
                    {h}
                  </Button>
                ))}
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-3">
              <Switch
                checked={hideBait}
                onCheckedChange={setHideBait}
                label="Hide Bait-Wall Pairs"
              />
              <Select
                value={sortBy}
                onChange={(e) => setSortBy(e.target.value as SortKey)}
              >
                <option value="fit">Sort: Best fit for wallet</option>
                <option value="roi">Sort: ROI %</option>
                <option value="gold">Sort: Profit / 10k Gold</option>
                <option value="winrate">Sort: Winrate</option>
                <option value="cap">Sort: Safe Cap</option>
              </Select>
            </div>
          </CardHeader>

          <div className="overflow-x-auto">
            <table className="w-full border-collapse text-left">
              <thead>
                <tr className="border-b border-[#27272a] bg-white/[0.015] text-[11px] font-semibold uppercase tracking-wider text-[#71717a]">
                  <th className="px-4 py-2.5">Currency Pair</th>
                  <th className="px-4 py-2.5">Trend</th>
                  <th className="px-4 py-2.5">Source</th>
                  <th className="px-4 py-2.5">Signals</th>
                  <th className="px-4 py-2.5">ROI %</th>
                  <th className="px-4 py-2.5">Budget Fit · Net</th>
                  <th className="px-4 py-2.5">Profit / 10k Gold</th>
                  <th className="px-4 py-2.5">Safe Cap</th>
                  <th className="px-4 py-2.5">Persistence</th>
                  <th className="px-4 py-2.5">Winrate</th>
                  <th className="px-4 py-2.5 text-right">Action</th>
                </tr>
              </thead>
              <tbody>
                {filteredOpps.map((pair) => (
                  <tr
                    key={pair.id}
                    onClick={() => setSelectedPair(pair)}
                    className="border-b border-[#1e1e22] text-[12.5px] last:border-none hover:bg-white/[0.03] cursor-pointer"
                  >
                    <td className="px-4 py-2.5">
                      <div className="flex items-center gap-2">
                        <CurrencyIcon
                          assetId={pair.baseAsset}
                          displayName={pair.baseName}
                          iconUrl={pair.baseIconUrl}
                          size="sm"
                        />
                        <span className="font-medium text-[#fafafa]">
                          {pair.path && pair.path.length >= 2
                            ? pair.path.join(' → ')
                            : `${pair.baseName} → ${pair.quoteName}`}
                        </span>
                        <CurrencyIcon
                          assetId={pair.quoteAsset}
                          displayName={pair.quoteName}
                          iconUrl={pair.quoteIconUrl}
                          size="sm"
                        />
                        {pair.baitWall && <Badge variant="rose">Bait</Badge>}
                        {pair.isHighRisk && <Badge variant="rose">Risk</Badge>}
                      </div>
                    </td>
                    <td className="px-4 py-2.5">
                      <PriceSparkline
                        values={pair.priceHistory ?? []}
                        positive={(pair.slope24hPct ?? 0) >= 0}
                        mode="inline"
                      />
                    </td>
                    <td className="px-4 py-2.5">{sourceBadge(pair.source)}</td>
                    <td className="px-4 py-2.5">
                      <div className="flex flex-wrap gap-1">
                        {pair.signals.length > 0 ? (
                          pair.signals.map((sig) => (
                            <Badge
                              key={sig}
                              variant={
                                sig === 'SPIKE' || sig === 'SURGE'
                                  ? 'gold'
                                  : sig === 'DUMP' || sig === 'DRYING'
                                    ? 'amber'
                                    : 'zinc'
                              }
                            >
                              {sig === 'MULTIHOP' && pair.legs && pair.legs.length > 0
                                ? `${pair.legs.length}-HOP`
                                : sig}
                            </Badge>
                          ))
                        ) : (
                          <span className="text-[#71717a]">—</span>
                        )}
                      </div>
                    </td>
                    <td className="mono px-4 py-2.5 font-semibold text-[#34d399]">
                      {formatPct(pair.spreadPct)}
                    </td>
                    <td className="mono px-4 py-2.5 text-[11.5px] text-[#fafafa]">
                      {pair.executionPlan ? (
                        <div className="flex flex-col gap-0.5">
                          <span className={
                            pair.executionPlan.executable && walletTracked
                              ? 'text-[#34d399]'
                              : pair.executionPlan.executable && !walletTracked
                                ? 'text-[#a1a1aa]'
                                : 'text-[#fbbf24]'
                          }>
                            {pair.executionPlan.executable
                              ? `${formatInt(pair.executionPlan.wholeUnits)} units${walletTracked ? '' : ' · wallet untracked'}`
                              : pair.executionPlan.warning ?? 'Unavailable'}
                          </span>
                          {pair.executionPlan.executable && (
                            <span className="text-[10.5px] text-[#a1a1aa]">
                              Net {formatSigned(pair.executionPlan.netProfitQuoteInt, '', 0)} {pair.executionPlan.startCurrency}
                            </span>
                          )}
                        </div>
                      ) : (
                        <span className="text-[#71717a]">—</span>
                      )}
                    </td>
                    <td className="mono px-4 py-2.5 text-[#e5c354]">
                      {pair.profitPer10kGold !== undefined
                        ? formatSigned(pair.profitPer10kGold, ' ex', 1)
                        : '—'}
                    </td>
                    <td className="mono px-4 py-2.5 text-[#fafafa]">
                      {formatNumber(pair.safeCapDiv ?? pair.hourlyVolumeDiv * 0.15, 1)} div
                    </td>
                    <td className="mono px-4 py-2.5 text-[#a1a1aa]">
                      {pair.persistenceHits}/{pair.persistenceWindow}h
                    </td>
                    <td className="mono px-4 py-2.5 text-[#fafafa]">
                      {Math.round(pair.winratePct)}%
                    </td>
                    <td className="px-4 py-2.5 text-right" onClick={(e) => e.stopPropagation()}>
                      <Button
                        size="sm"
                        variant="gold"
                        onClick={() => void onPinMarketPair(pair.id)}
                      >
                        <Pin className="h-3 w-3" />
                        Pin
                      </Button>
                    </td>
                  </tr>
                ))}
                {filteredOpps.length === 0 && (
                  <tr>
                    <td colSpan={11} className="px-4 py-10 text-center text-[#71717a]">
                      No opportunities match the active filters.
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        </Card>
        </div>
      )}

      {/* Tab 3.2: Source Health */}
      {activeTab === 'health' && (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
          {sourceHealth.map((src) => {
            const isOk = src.status === 'LIVE';
            const isCached = src.status === 'CACHED';
            return (
              <Card key={src.name}>
                <CardHeader>
                  <CardTitle>
                    <span
                      className={`h-2 w-2 rounded-full ${
                        isOk
                          ? 'bg-[#10b981] shadow-[0_0_8px_rgba(16,185,129,0.55)]'
                          : isCached
                            ? 'bg-[#f59e0b]'
                            : 'bg-[#f43f5e]'
                      }`}
                    />
                    <span>{src.name}</span>
                  </CardTitle>
                  <Badge variant={isOk ? 'emerald' : isCached ? 'amber' : 'rose'}>
                    {src.status}
                  </Badge>
                </CardHeader>
                <CardContent className="flex flex-col gap-2.5 text-[12px]">
                  <div className="flex items-center justify-between">
                    <span className="text-[#71717a]">Last Sync</span>
                    <span className="mono text-[#fafafa]">{formatAge(src.lastUpdatedMs)}</span>
                  </div>
                  <div className="flex items-center justify-between">
                    <span className="text-[#71717a]">Tracked Pairs / Rows</span>
                    <span className="mono text-[#fafafa]">{src.pairCount}</span>
                  </div>
                  {src.latencyMs !== undefined && (
                    <div className="flex items-center justify-between">
                      <span className="text-[#71717a]">Latency</span>
                      <span className="mono text-[#34d399]">{src.latencyMs} ms</span>
                    </div>
                  )}
                  {src.error && (
                    <div className="rounded-[7px] border border-[#f43f5e]/30 bg-[#f43f5e]/10 px-2.5 py-1.5 text-[11px] text-[#fb7185]">
                      {src.error}
                    </div>
                  )}
                </CardContent>
              </Card>
            );
          })}

          {/* Storage / Remote Hub Summary Card */}
          <Card>
            <CardHeader>
              <CardTitle>
                {config.serverMode === 'remote_hub' ? (
                  <Globe className="h-4 w-4 text-[#d4af37]" />
                ) : (
                  <Database className="h-4 w-4 text-[#d4af37]" />
                )}
                <span>
                  {config.serverMode === 'remote_hub'
                    ? 'Remote Tailscale Hub'
                    : 'Local SQLite Storage'}
                </span>
              </CardTitle>
              <Badge variant="gold">
                {config.serverMode === 'remote_hub'
                  ? 'HUB'
                  : `WAL · v${storage.schemaVersion}`}
              </Badge>
            </CardHeader>
            <CardContent className="flex flex-col gap-2.5 text-[12px]">
              <div className="flex items-center justify-between">
                <span className="text-[#71717a]">Mode</span>
                <span className="mono text-[#fafafa]">
                  {config.serverMode === 'remote_hub' ? 'Remote Hub Client' : 'Standalone'}
                </span>
              </div>
              <div className="flex items-center justify-between">
                <span className="text-[#71717a]">Endpoint / Journal</span>
                <span className="mono text-[#34d399]">
                  {config.serverMode === 'remote_hub'
                    ? config.hubUrl
                    : `${storage.journalMode} Active`}
                </span>
              </div>
              <div className="flex items-center justify-between">
                <span className="text-[#71717a]">Auto-Backups</span>
                <span className="mono text-[#fafafa]">{storage.backups.length} snapshots</span>
              </div>
            </CardContent>
          </Card>
        </div>
      )}

      {/* Tab 3.3: Discord Board */}
      {activeTab === 'discord' && (
        <div className="flex flex-col gap-4">
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-[9px] border border-[#27272a] bg-[#141417] px-4 py-3">
            <div>
              <div className="flex items-center gap-2 text-[13px] font-semibold text-[#fafafa]">
                <span>Simplified Board-Only Discord Mode</span>
                <Badge variant={config.discordMode === 'off' ? 'zinc' : 'emerald'}>
                  {config.discordMode.toUpperCase()}
                </Badge>
              </div>
              <div className="mt-0.5 text-[12px] text-[#a1a1aa]">
                One compact market board embed edited in-place every {config.discordIntervalMins}{' '}
                minutes — zero channel spam.
              </div>
            </div>
            <div className="flex items-center gap-2">
              <Button
                variant="default"
                size="sm"
                disabled={loadingPreviews}
                onClick={() => void loadBoardPreviews()}
              >
                <RefreshCw className={`h-3.5 w-3.5 ${loadingPreviews ? 'animate-spin' : ''}`} />
                Refresh Capture
              </Button>
              <Button
                variant="gold"
                size="sm"
                disabled={postingDiscord}
                onClick={() => void handlePostBoardNow()}
              >
                <Send className="h-3.5 w-3.5" />
                {postingDiscord ? 'Posting...' : 'Post / Update Board Now'}
              </Button>
            </div>
          </div>

          {lastBoardPostMsg && (
            <div className="rounded-[9px] border border-[#10b981]/30 bg-[#10b981]/10 px-3.5 py-2 text-[12px] text-[#a7f3d0]">
              {lastBoardPostMsg}
            </div>
          )}

          {/* Discord Compact Embed Preview */}
          <div className="rounded-[12px] border border-[#2e3035] bg-[#1e1f22] p-4">
            <div className="mb-3.5 flex flex-wrap items-center justify-between gap-2 border-b border-[#2e3035] pb-2.5">
              <div className="flex items-center gap-2 font-semibold text-[#dbdee1]">
                <span className="text-[#71717a]">#</span>
                <span>poe2-market-board</span>
                {config.discordChannelId && (
                  <span className="mono text-[11px] font-normal text-[#949ba4]">
                    ({config.discordChannelId})
                  </span>
                )}
              </div>
              <Badge variant="zinc" className="mono">
                {config.discordMessageId
                  ? `PATCH Message #${config.discordMessageId}`
                  : 'Next post creates pin target'}
              </Badge>
            </div>

            <div className="flex gap-3.5">
              <div className="grid h-9 w-9 shrink-0 place-items-center rounded-full border border-[#d4af37] bg-[#141417] text-[#d4af37]">
                <ShieldCheck className="h-4 w-4" />
              </div>
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <span className="font-semibold text-[#f2f3f5]">Hideout Warrior</span>
                  <span className="rounded bg-[#5865f2] px-1.5 py-0.5 text-[10px] font-bold text-white">
                    APP
                  </span>
                  <span className="text-[11px] text-[#949ba4]">
                    Hourly In-Place Board Preview
                  </span>
                </div>

                <div className="mt-2 max-w-[680px] rounded-r-[8px] rounded-l-[4px] border-l-[3.5px] border-[#d4af37] bg-[#2b2d31] px-4 py-3.5">
                  <div className="mb-2 flex items-center justify-between gap-2">
                    <span className="text-[14px] font-bold text-[#f6e08b]">
                      Hideout Warrior v1.0 &bull; Top Flip Board
                    </span>
                    <Badge variant="emerald">{config.league}</Badge>
                  </div>
                  <p className="mb-3 text-[12px] text-[#b5bac1]">
                    Dual Obsidian &amp; Gold PNG captures (GGG Official + Poe2Scout Pulse) edited in-place.
                  </p>

                  {boardPreviews ? (
                    <div className="flex flex-col gap-3">
                      <div className="overflow-hidden rounded-[8px] border border-[#35373c] bg-[#0a0b0f]">
                        <img
                          src={boardPreviews.gggDataUrl}
                          alt="GGG Official Market Board Capture"
                          className="h-auto w-full object-contain"
                        />
                      </div>
                      <div className="overflow-hidden rounded-[8px] border border-[#35373c] bg-[#0a0b0f]">
                        <img
                          src={boardPreviews.scoutDataUrl}
                          alt="Poe2Scout Pulse Market Board Capture"
                          className="h-auto w-full object-contain"
                        />
                      </div>
                    </div>
                  ) : (
                    <div className="mono rounded-[6px] border border-[#35373c] bg-[#1e1f22] px-4 py-8 text-center text-[12px] text-[#949ba4]">
                      {loadingPreviews
                        ? 'Rendering Obsidian & Gold PNG board captures...'
                        : 'Click Refresh Capture to render the Discord board PNGs.'}
                    </div>
                  )}

                  <div className="mt-3 flex flex-wrap items-center justify-between gap-2 text-[11px] text-[#949ba4]">
                    <span>
                      Quiet Hours: {String(config.discordQuietStartHour).padStart(2, '0')}:00
                      &ndash;{String(config.discordQuietEndHour).padStart(2, '0')}:00 &middot;
                      Edited in-place
                    </span>
                    <span className="mono">v1.0.0</span>
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>
      )}

      <OpportunityDrawer
        pair={selectedPair ? opportunities.find((pair) => pair.id === selectedPair.id) ?? null : null}
        wallet={wallet}
        budgetAmount={config.budgetAmount ?? 100}
        budgetCurrency={config.budgetCurrency ?? 'exalted'}
        strategy={config.flipStrategy ?? 'fast_undercut'}
        onStrategyChange={(s) => void onSaveConfig({ ...config, flipStrategy: s })}
        onPinPair={onPinMarketPair}
        onClose={() => setSelectedPair(null)}
        onNotify={onNotify}
      />
    </div>
  );
}
