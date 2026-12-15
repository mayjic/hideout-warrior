import { useMemo, useState } from 'react';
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
import { api } from '@/lib/api';
import { formatAge, formatNumber, formatPct, formatSigned } from '@/lib/format';
import type { AppConfig, MarketPair, SourceHealth, StorageInfo } from '@/types';

export interface MarketBoardPageProps {
  opportunities: MarketPair[];
  sourceHealth: SourceHealth[];
  config: AppConfig;
  storage: StorageInfo;
  onRefreshFeeds: () => Promise<void>;
  onPinMarketPair: (pairId: string) => Promise<void>;
  onDiscordPosted: (messageId: string) => void;
  onNotify: (msg: string, tone?: 'gold' | 'emerald' | 'rose' | 'zinc') => void;
}

type MarketTab = 'opportunities' | 'health' | 'discord';
type SourceFilter = 'ALL' | 'LIVE' | 'GGG_1H' | 'SCOUT';
type SortKey = 'roi' | 'gold' | 'winrate' | 'cap';

function sourceBadge(source: string) {
  const s = source.toUpperCase();
  if (s === 'LIVE') return <Badge variant="emerald">LIVE</Badge>;
  if (s.includes('GGG')) return <Badge variant="amber">GGG 1h</Badge>;
  return <Badge variant="indigo">SCOUT</Badge>;
}

export function MarketBoardPage({
  opportunities,
  sourceHealth,
  config,
  storage,
  onRefreshFeeds,
  onPinMarketPair,
  onDiscordPosted,
  onNotify,
}: MarketBoardPageProps) {
  const [activeTab, setActiveTab] = useState<MarketTab>('opportunities');
  const [search, setSearch] = useState('');
  const [sourceFilter, setSourceFilter] = useState<SourceFilter>('ALL');
  const [hideBait, setHideBait] = useState(false);
  const [sortBy, setSortBy] = useState<SortKey>('roi');
  const [refreshing, setRefreshing] = useState(false);
  const [postingDiscord, setPostingDiscord] = useState(false);
  const [lastBoardPostMsg, setLastBoardPostMsg] = useState<string | null>(null);

  const filteredOpps = useMemo(() => {
    const q = search.trim().toLowerCase();
    const list = opportunities.filter((item) => {
      if (hideBait && item.baitWall) return false;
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
  }, [opportunities, search, sourceFilter, hideBait, sortBy]);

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
              count: `${healthyCount}/${Math.max(sourceHealth.length, 3)} OK`,
            },
            { id: 'discord', label: 'Discord Board' },
          ]}
        />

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

      {/* Tab 3.1: Opportunities */}
      {activeTab === 'opportunities' && (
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
                  <th className="px-4 py-2.5">Source</th>
                  <th className="px-4 py-2.5">Signals</th>
                  <th className="px-4 py-2.5">ROI %</th>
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
                    className="border-b border-[#1e1e22] text-[12.5px] last:border-none hover:bg-white/[0.02]"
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
                          {pair.baseName} &rarr; {pair.quoteName}
                        </span>
                        {pair.baitWall && <Badge variant="rose">Bait</Badge>}
                      </div>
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
                              {sig}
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
                    <td className="px-4 py-2.5 text-right">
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
                    <td colSpan={9} className="px-4 py-10 text-center text-[#71717a]">
                      No opportunities match the active filters.
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        </Card>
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
                    Top persistent Currency Exchange spreads verified against LIVE Alt scans, GGG 1h, and Poe2Scout.
                  </p>

                  <div className="mono flex flex-col gap-1.5 rounded-[6px] border border-[#35373c] bg-[#1e1f22] px-3 py-2.5 text-[11.5px] text-[#dbdee1]">
                    {topBoardRows.map((row, idx) => (
                      <div
                        key={row.id}
                        className="flex items-center justify-between gap-2 border-b border-white/[0.04] pb-1 last:border-none last:pb-0"
                      >
                        <span className="truncate">
                          <span className="text-[#949ba4]">{idx + 1}.</span>{' '}
                          <strong className="text-[#fafafa]">
                            {row.baseName} &rarr; {row.quoteName}
                          </strong>
                        </span>
                        <span className="shrink-0">
                          <span className="text-[#34d399]">{formatPct(row.spreadPct)}</span>{' '}
                          <span className="text-[#949ba4]">|</span>{' '}
                          <span className="text-[#e5c354]">{row.source}</span>{' '}
                          <span className="text-[#949ba4]">|</span>{' '}
                          <span>{Math.round(row.winratePct)}% WR</span>
                        </span>
                      </div>
                    ))}
                    {topBoardRows.length === 0 && (
                      <span className="text-[#949ba4]">No market opportunities loaded yet.</span>
                    )}
                  </div>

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
    </div>
  );
}
