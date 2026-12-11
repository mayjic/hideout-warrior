import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Activity,
  ArrowUpDown,
  BookOpen,
  CheckCircle2,
  Flame,
  Lock,
  Pin,
  Radio,
  RefreshCw,
  ShieldAlert,
  SlidersHorizontal,
  TrendingDown,
  Unlock,
  Wifi,
  WifiOff,
  X,
} from 'lucide-react';
import { Avatar, AvatarFallback } from '@/components/ui/8bit/avatar';
import { Badge } from '@/components/ui/8bit/badge';
import { Button } from '@/components/ui/8bit/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/8bit/card';
import { Checkbox } from '@/components/ui/8bit/checkbox';
import { Combobox, type ComboboxOption } from '@/components/ui/8bit/combobox';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/8bit/dropdown-menu';
import { Input } from '@/components/ui/8bit/input';
import { Label } from '@/components/ui/8bit/label';
import {
  Pagination,
  PaginationContent,
  PaginationItem,
  PaginationLink,
  PaginationNext,
  PaginationPrevious,
} from '@/components/ui/8bit/pagination';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/8bit/select';
import { Spinner } from '@/components/ui/8bit/spinner';
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/8bit/table';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/8bit/tooltip';
import { LiveCoveragePanel } from './components/LiveCoveragePanel';
import { ManualBook } from './components/ManualBook';
import { OpportunityDrawer } from './components/OpportunityDrawer';
import { SIGNAL_META, SignalLegend } from './components/SignalLegend';
import { Sparkline } from './components/Sparkline';
import {
  fetchBoard,
  fetchMe,
  getSavedNickname,
  rejectLiveBook,
  setSavedNickname,
  toggleClaim,
  updateProfile,
} from './lib/api';
import { formatCategoryLabel } from './lib/categories';
import type {
  BoardResponse,
  BudgetCurrency,
  FlipStrategy,
  MarketSource,
  Opportunity,
  PricingModeFilter,
  UserIdentity,
} from './types';

type TabKey = 'opportunities' | 'coverage' | 'manual';
type KindFilter = 'ALL' | 'spread' | 'arb';
type SortKey = 'default' | 'roi_pct' | 'profit' | 'safe_cap' | 'persist' | 'winrate';

interface PinnedFlip {
  id: string;
  label: string;
  buySell: string;
  profitText: string;
  roiPct: number;
}

const PINNED_KEY = 'hw_pinned_flips';

const BUDGET_PRESETS_BY_CURRENCY: Record<BudgetCurrency, string[]> = {
  exalt: ['20', '50', '100', '500'],
  chaos: ['5', '20', '50', '100'],
  divine: ['1', '5', '20', '50'],
};

const BUDGET_CURRENCY_META: Record<
  BudgetCurrency,
  { label: string; short: string; suffix: string; fallbackColor: string; fallbackChar: string }
> = {
  exalt: { label: 'Exalted Orb', short: 'Ex', suffix: 'ex', fallbackColor: '#fbbf24', fallbackChar: 'E' },
  chaos: { label: 'Chaos Orb', short: 'Chaos', suffix: 'c', fallbackColor: '#38bdf8', fallbackChar: 'C' },
  divine: { label: 'Divine Orb', short: 'Div', suffix: 'd', fallbackColor: '#e3c47a', fallbackChar: 'D' },
};

const HOP_OPTIONS = [2, 3, 4, 5];
const SOURCE_LABELS: Record<MarketSource, string> = {
  hybrid: 'Hybrid (GGG + poe2scout)',
  ggg: 'GGG Official Hourly',
  poe2scout: 'poe2scout Intra-Hour',
};
const STRATEGY_LABELS: Record<FlipStrategy, string> = {
  fast_undercut: 'Fast Undercut (Queue #1)',
  match_top: 'Match Top Book',
  patient_wall: 'Patient Wall-Beat',
  instant_sweep: 'Instant Sweep',
};
const MODE_LABELS: Record<PricingModeFilter, string> = {
  both: 'Both (Limit + VWAP)',
  spread: 'Passive Limit Spreads',
  vwap: 'Conservative VWAP Arb',
};
const DEFAULT_PROFILE_COLORS = [
  '#4ade80',
  '#38bdf8',
  '#fbbf24',
  '#f472b6',
  '#a78bfa',
  '#fb923c',
  '#2dd4bf',
  '#f87171',
];

function CurrencyIcon({
  src,
  fallbackText,
  fallbackColor,
}: {
  src?: string | null;
  fallbackText: string;
  fallbackColor: string;
}) {
  const [broken, setBroken] = useState(false);
  if (src && !broken) {
    return (
      <img
        src={src}
        alt={fallbackText}
        onError={() => setBroken(true)}
        className="h-4 w-4 rounded-sm object-contain shrink-0"
      />
    );
  }
  return (
    <span
      style={{ color: fallbackColor, borderColor: fallbackColor }}
      className="inline-flex h-4 w-4 items-center justify-center rounded-full border text-[9px] font-bold shrink-0"
    >
      {fallbackText}
    </span>
  );
}

export function App() {
  const isCompact = useMemo(() => {
    try {
      return new URLSearchParams(window.location.search).get('compact') === '1';
    } catch {
      return false;
    }
  }, []);

  const PAGE_SIZE = isCompact ? 10 : 15;

  const [tab, setTab] = useState<TabKey>('opportunities');
  const [advancedMode, setAdvancedMode] = useState<boolean>(false);
  const [source, setSource] = useState<MarketSource>('hybrid');
  const [strategy, setStrategy] = useState<FlipStrategy>('fast_undercut');
  const [mode, setMode] = useState<PricingModeFilter>('both');
  const [steps, setSteps] = useState<number>(3);
  const [budgetCurrency, setBudgetCurrency] = useState<BudgetCurrency>('exalt');
  const [budget, setBudget] = useState<string>('50');
  const [budgetCheck, setBudgetCheck] = useState<boolean>(false);
  const [skipThinWalls, setSkipThinWalls] = useState<boolean>(true);
  const [minRoi, setMinRoi] = useState<string>('3');
  const [query, setQuery] = useState<string>('');
  const [pinnedFlips, setPinnedFlips] = useState<PinnedFlip[]>(() => {
    try {
      const raw = localStorage.getItem(PINNED_KEY);
      return raw ? (JSON.parse(raw) as PinnedFlip[]) : [];
    } catch {
      return [];
    }
  });

  const [kindFilter, setKindFilter] = useState<KindFilter>('ALL');
  const [liveOnly, setLiveOnly] = useState<boolean>(false);
  const [hideRisky, setHideRisky] = useState<boolean>(false);
  const [categoryFilter, setCategoryFilter] = useState<string>('ALL');
  const [sortKey, setSortKey] = useState<SortKey>('default');
  const [sortDir, setSortDir] = useState<'desc' | 'asc'>('desc');
  const [page, setPage] = useState<number>(1);

  const [board, setBoard] = useState<BoardResponse | null>(null);
  const [loading, setLoading] = useState<boolean>(true);
  const [error, setError] = useState<string | null>(null);
  const [wsConnected, setWsConnected] = useState<boolean>(false);
  const [selectedOppId, setSelectedOppId] = useState<string | null>(null);

  const [profileColors, setProfileColors] = useState<string[]>(DEFAULT_PROFILE_COLORS);
  const [identity, setIdentity] = useState<UserIdentity>({
    name: getSavedNickname(),
    login: null,
    ip: null,
    color: '#4ade80',
    source: 'fallback',
  });
  const [nickDraft, setNickDraft] = useState(getSavedNickname());
  const [colorDraft, setColorDraft] = useState('#4ade80');
  const [savingProfile, setSavingProfile] = useState(false);

  useEffect(() => {
    fetchMe()
      .then((res) => {
        if (res.profile_colors?.length) {
          setProfileColors(res.profile_colors);
        }
        setIdentity(res.identity);
        setNickDraft(res.identity.name);
        setColorDraft(res.identity.color || '#4ade80');
        setSavedNickname(res.identity.name);
      })
      .catch(() => {});
  }, []);

  const load = useCallback(
    async (refresh = false) => {
      setLoading(true);
      setError(null);
      try {
        const data = await fetchBoard({
          source,
          strategy,
          mode,
          steps,
          budget,
          budgetCurrency,
          budgetCheck,
          skipThinWalls,
          minRoi,
          q: query,
          refresh,
        });
        setBoard(data);
      } catch (err) {
        setError(err instanceof Error ? err.message : 'Failed to load board');
      } finally {
        setLoading(false);
      }
    },
    [source, strategy, mode, steps, budget, budgetCurrency, budgetCheck, skipThinWalls, minRoi, query],
  );

  useEffect(() => {
    void load(false);
  }, [load]);

  useEffect(() => {
    setPage(1);
  }, [kindFilter, liveOnly, hideRisky, categoryFilter, sortKey, sortDir, query]);

  useEffect(() => {
    let ws: WebSocket | null = null;
    let timer: number | null = null;
    let disposed = false;

    const connect = () => {
      if (disposed) return;
      const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
      ws = new WebSocket(`${proto}//${window.location.host}/ws`);
      ws.onopen = () => setWsConnected(true);
      ws.onclose = () => {
        setWsConnected(false);
        if (!disposed) {
          timer = window.setTimeout(connect, 3000);
        }
      };
      ws.onmessage = (evt) => {
        try {
          const msg = JSON.parse(evt.data);
          if (msg.type === 'board_updated') {
            void load(false);
          } else if (msg.type === 'claims_updated' && Array.isArray(msg.claims)) {
            setBoard((prev) => (prev ? { ...prev, claims: msg.claims } : prev));
          }
        } catch {
          // ignore malformed messages
        }
      };
    };

    connect();
    return () => {
      disposed = true;
      if (timer !== null) window.clearTimeout(timer);
      if (ws) ws.close();
    };
  }, [load]);

  const currentUser = identity.name || getSavedNickname();
  const userColor = identity.color || '#4ade80';
  const rawOpps = board?.opportunities ?? [];
  const liveBooks = board?.live_books ?? [];
  const claims = board?.claims ?? [];
  const freshCount = liveBooks.filter((b) => b.is_fresh).length;
  const hasBudget = Boolean(board?.budget_div && board.budget_div > 0);

  const availableCategories = useMemo(() => {
    const cats = new Set<string>();
    for (const o of rawOpps) {
      if (o.category) cats.add(o.category);
    }
    return Array.from(cats).sort((a, b) =>
      formatCategoryLabel(a).localeCompare(formatCategoryLabel(b)),
    );
  }, [rawOpps]);

  const filteredAndSorted = useMemo(() => {
    const list = rawOpps.filter((o) => {
      if (!advancedMode && o.steps > 2 && o.kind !== 'spread') return false;
      if (kindFilter !== 'ALL' && o.kind !== kindFilter) return false;
      if (liveOnly && !o.has_live_override) return false;
      if (hideRisky && (o.signals.includes('Dump') || o.trend_winrate_pct < 50)) return false;
      if (categoryFilter !== 'ALL' && (o.category || 'currency') !== categoryFilter) {
        return false;
      }
      return true;
    });

    if (sortKey === 'default') return list;

    const dir = sortDir === 'desc' ? -1 : 1;
    return [...list].sort((a, b) => {
      let va = 0;
      let vb = 0;
      if (sortKey === 'roi_pct') {
        va = a.roi_pct;
        vb = b.roi_pct;
      } else if (sortKey === 'profit') {
        va = hasBudget ? a.est_profit_div : a.profit_per_div;
        vb = hasBudget ? b.est_profit_div : b.profit_per_div;
      } else if (sortKey === 'safe_cap') {
        va = a.max_safe_cap_div;
        vb = b.max_safe_cap_div;
      } else if (sortKey === 'persist') {
        va = a.persistence_hits;
        vb = b.persistence_hits;
      } else if (sortKey === 'winrate') {
        va = a.trend_winrate_pct;
        vb = b.trend_winrate_pct;
      }
      return (va - vb) * dir;
    });
  }, [rawOpps, advancedMode, kindFilter, liveOnly, hideRisky, categoryFilter, sortKey, sortDir, hasBudget]);

  const totalPages = Math.max(1, Math.ceil(filteredAndSorted.length / PAGE_SIZE));
  const safePage = Math.min(page, totalPages);
  const pagedOpps = useMemo(
    () => filteredAndSorted.slice((safePage - 1) * PAGE_SIZE, safePage * PAGE_SIZE),
    [filteredAndSorted, safePage, PAGE_SIZE],
  );

  const visiblePageNumbers = useMemo(() => {
    const start = Math.max(1, safePage - 2);
    const end = Math.min(totalPages, start + 4);
    const nums: number[] = [];
    for (let p = Math.max(1, end - 4); p <= end; p++) nums.push(p);
    return nums;
  }, [safePage, totalPages]);

  const selectedOpp: Opportunity | null = useMemo(
    () => rawOpps.find((o) => o.opportunity_id === selectedOppId) ?? null,
    [rawOpps, selectedOppId],
  );

  const claimMap = useMemo(() => {
    const m = new Map<string, (typeof claims)[number]>();
    for (const c of claims) m.set(c.opportunity_id, c);
    return m;
  }, [claims]);

  const handleSort = (key: SortKey) => {
    if (sortKey === key) {
      setSortDir((d) => (d === 'desc' ? 'asc' : 'desc'));
    } else {
      setSortKey(key);
      setSortDir('desc');
    }
  };

  const handleToggleClaim = async (oppId: string) => {
    const res = await toggleClaim(oppId, currentUser);
    setBoard((prev) => (prev ? { ...prev, claims: res.claims } : prev));
  };

  const handleRejectBook = async (haveId: string, wantId: string, league: string) => {
    await rejectLiveBook(haveId, wantId, league);
    await load(false);
  };

  const handleSaveProfile = async (e: React.FormEvent) => {
    e.preventDefault();
    const cleaned = nickDraft.trim() || 'Trader';
    setSavingProfile(true);
    try {
      const res = await updateProfile(cleaned, colorDraft);
      setIdentity(res.identity);
      setSavedNickname(res.identity.name);
    } catch {
      setSavedNickname(cleaned);
      setIdentity((prev) => ({ ...prev, name: cleaned, color: colorDraft }));
    } finally {
      setSavingProfile(false);
    }
  };

  const surges = board?.highlights.volume_surges ?? [];
  const initials = currentUser.slice(0, 2).toUpperCase() || 'TR';
  const divEx = board?.highlights.divine_to_exalt || 100;
  const chaosEx = board?.highlights.chaos_to_exalt || 4;
  const divExChange = board?.highlights.div_ex_change_pct ?? null;
  const activeCurrencyMeta = BUDGET_CURRENCY_META[budgetCurrency];
  const budgetPresets = BUDGET_PRESETS_BY_CURRENCY[budgetCurrency];

  const currencyComboboxOptions: ComboboxOption[] = useMemo(() => {
    const opts = board?.currency_options ?? [];
    return opts.map((c) => ({
      value: c.name,
      label: c.name,
      iconSrc: c.icon_src,
      badge: formatCategoryLabel(c.category),
    }));
  }, [board?.currency_options]);

  const formatBuySell = (o: Opportunity): string => {
    if (o.legs.length >= 2) {
      const l0 = o.legs[0];
      const l1 = o.legs[1];
      const buyRatio = l0.effective_ratio > 0 ? l0.effective_ratio.toPrecision(3) : '?';
      const sellRatio = l1.effective_ratio > 0 ? l1.effective_ratio.toPrecision(3) : '?';
      return `${buyRatio} -> ${sellRatio}`;
    }
    return o.leg_summaries[0] || o.path.join(' -> ');
  };

  const formatProfitInSelectedCurrency = (o: Opportunity): string => {
    const cMeta = BUDGET_CURRENCY_META[budgetCurrency];
    if (!hasBudget) {
      return `+${o.roi_pct.toFixed(1)}% / unit`;
    }
    if (budgetCurrency === 'exalt') {
      return `+${o.est_profit_exalt.toFixed(1)} ${cMeta.short}`;
    }
    if (budgetCurrency === 'chaos') {
      const val = o.est_profit_chaos ?? (chaosEx > 0 ? o.est_profit_exalt / chaosEx : 0);
      return `+${val.toFixed(1)} ${cMeta.short}`;
    }
    return `+${o.est_profit_div.toFixed(2)} ${cMeta.short}`;
  };

  const savePins = (next: PinnedFlip[]) => {
    setPinnedFlips(next);
    try {
      localStorage.setItem(PINNED_KEY, JSON.stringify(next));
    } catch {
      // ignore storage errors
    }
  };

  const handleTogglePin = (o: Opportunity) => {
    const exists = pinnedFlips.some((p) => p.id === o.opportunity_id);
    if (exists) {
      savePins(pinnedFlips.filter((p) => p.id !== o.opportunity_id));
      return;
    }
    const label =
      o.kind === 'spread' && o.path.length >= 2 ? `${o.path[1]} / ${o.path[0]}` : o.path.join(' -> ');
    const entry: PinnedFlip = {
      id: o.opportunity_id,
      label,
      buySell: formatBuySell(o),
      profitText: formatProfitInSelectedCurrency(o),
      roiPct: o.roi_pct,
    };
    savePins([entry, ...pinnedFlips].slice(0, 3));
  };

  return (
    <div className="min-h-screen text-[#ebe0cc]">
      {/* Header */}
      <header className="sticky top-0 z-30 border-b-4 border-[#6e552c] bg-[#14100c]/95 shadow-lg">
        <div
          className={`mx-auto flex max-w-[1440px] flex-wrap items-center justify-between gap-3 ${
            isCompact ? 'px-3 py-2.5' : 'px-5 py-3'
          }`}
        >
          <div>
            <div className="flex flex-wrap items-center gap-4">
              <h1
                className={`retro text-[#f4d78b] ${
                  isCompact ? 'text-xs' : 'text-sm'
                }`}
              >
                HIDEOUT WARRIOR
              </h1>
              <Badge
                font="normal"
                className={
                  wsConnected
                    ? 'bg-emerald-800 border-emerald-700 text-emerald-100 text-[11px]'
                    : 'bg-stone-800 border-stone-700 text-stone-300 text-[11px]'
                }
              >
                {wsConnected ? <Wifi className="h-3 w-3 mr-1" /> : <WifiOff className="h-3 w-3 mr-1" />}
                {wsConnected ? 'Live' : 'Offline'}
              </Badge>
            </div>
            <p className="text-xs text-[#9c8d77] mt-1">
              {board
                ? `League: ${board.league} \u2022 Source: ${board.source.toUpperCase()} \u2022 Updated: ${board.updated_utc} \u2022 ${filteredAndSorted.length}/${rawOpps.length} opps`
                : 'Loading market snapshot...'}
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-4 text-xs">
            <Badge
              font="normal"
              variant="secondary"
              className="px-2.5 py-1 font-mono text-xs gap-1.5"
            >
              <CurrencyIcon
                src={board?.highlights.divine_icon_src}
                fallbackText="D"
                fallbackColor="#e3c47a"
              />
              <span>1 Div =</span>
              <strong className="text-[#e3c47a]">{board?.highlights.divine_to_exalt ?? '--'}</strong>
              <CurrencyIcon
                src={board?.highlights.exalt_icon_src}
                fallbackText="E"
                fallbackColor="#fbbf24"
              />
              <span className="text-[#9c8d77]">Ex</span>
              {divExChange !== null && divExChange !== 0 && (
                <span
                  className={`text-[9px] ml-1 ${
                    divExChange > 0 ? 'text-[#4ade80]' : 'text-[#f87171]'
                  }`}
                >
                  ({divExChange > 0 ? '+' : ''}
                  {divExChange}%)
                </span>
              )}
            </Badge>

            <Badge
              font="normal"
              variant="secondary"
              className="px-2.5 py-1 font-mono text-xs gap-1.5"
            >
              <CurrencyIcon
                src={board?.highlights.chaos_icon_src}
                fallbackText="C"
                fallbackColor="#38bdf8"
              />
              <span>1 Chaos =</span>
              <strong className="text-[#e3c47a]">{board?.highlights.chaos_to_exalt ?? '--'}</strong>
              <CurrencyIcon
                src={board?.highlights.exalt_icon_src}
                fallbackText="E"
                fallbackColor="#fbbf24"
              />
              <span className="text-[#9c8d77]">Ex</span>
              {divExChange !== null && divExChange !== 0 && (
                <span
                  className={`text-[9px] ml-1 ${
                    divExChange > 0 ? 'text-[#4ade80]' : 'text-[#f87171]'
                  }`}
                >
                  ({divExChange > 0 ? '+' : ''}
                  {divExChange}%)
                </span>
              )}
            </Badge>

            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button
                  type="button"
                  font="normal"
                  variant="outline"
                  size="sm"
                  className="gap-2"
                  title="Customize your IP-bound trader name & claim badge color"
                >
                  <Avatar font="normal" className="size-5">
                    <AvatarFallback
                      style={{ backgroundColor: userColor, color: '#0d0b09' }}
                      className="text-[10px] font-bold"
                    >
                      {initials}
                    </AvatarFallback>
                  </Avatar>
                  <span className="font-semibold">{currentUser}</span>
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent font="normal" align="end" className="w-72 p-3">
                <DropdownMenuLabel className="retro text-[10px] text-[#e3c47a] flex items-center justify-between">
                  <span>Trader Profile</span>
                  <span className="font-mono text-[10px] text-[#9c8d77] font-sans">
                    {identity.ip ? `IP: ${identity.ip}` : 'Local'}
                  </span>
                </DropdownMenuLabel>
                <DropdownMenuSeparator />
                <form onSubmit={handleSaveProfile} className="space-y-3 p-2">
                  <div className="space-y-1.5">
                    <Label font="normal" htmlFor="prof-nick" className="text-xs text-[#c7b89e]">
                      Display Name (Claims &amp; OCR)
                    </Label>
                    <Input
                      id="prof-nick"
                      font="normal"
                      value={nickDraft}
                      onChange={(e) => setNickDraft(e.target.value)}
                      maxLength={28}
                      className="w-full text-xs"
                    />
                  </div>
                  <div className="space-y-1.5">
                    <span className="text-xs text-[#c7b89e] block">Claim Badge Color</span>
                    <div className="flex flex-wrap gap-2">
                      {profileColors.map((col) => (
                        <button
                          key={col}
                          type="button"
                          onClick={() => setColorDraft(col)}
                          style={{ backgroundColor: col }}
                          className={`h-5 w-5 rounded-none border-2 cursor-pointer transition-transform ${
                            colorDraft === col
                              ? 'border-white scale-110'
                              : 'border-black/60 opacity-80 hover:opacity-100'
                          }`}
                        />
                      ))}
                    </div>
                  </div>
                  <div className="flex justify-end pt-1">
                    <Button type="submit" font="normal" size="sm" disabled={savingProfile}>
                      {savingProfile ? 'Saving...' : 'Save Profile'}
                    </Button>
                  </div>
                </form>
              </DropdownMenuContent>
            </DropdownMenu>
          </div>
        </div>
      </header>

      <main className={`mx-auto max-w-[1440px] ${isCompact ? 'p-3 space-y-4' : 'p-5 space-y-5'}`}>
        {/* Navigation Tabs */}
        <div className="flex flex-wrap items-center justify-between gap-3 px-1.5">
          <div className="flex flex-wrap gap-3 text-xs">
            <Button
              type="button"
              font="normal"
              size="sm"
              variant={tab === 'opportunities' ? 'default' : 'secondary'}
              onClick={() => setTab('opportunities')}
            >
              <Activity className="h-3.5 w-3.5" />
              Opportunities ({filteredAndSorted.length})
            </Button>
            <Button
              type="button"
              font="normal"
              size="sm"
              variant={tab === 'coverage' ? 'default' : 'secondary'}
              onClick={() => setTab('coverage')}
            >
              <Radio className="h-3.5 w-3.5 text-[#4ade80]" />
              Live Coverage ({freshCount} fresh)
            </Button>
            <Button
              type="button"
              font="normal"
              size="sm"
              variant={tab === 'manual' ? 'default' : 'secondary'}
              onClick={() => setTab('manual')}
            >
              <BookOpen className="h-3.5 w-3.5" />
              Manual Book
            </Button>
          </div>

          {loading && (
            <div className="flex items-center gap-2 text-xs text-[#e3c47a]">
              <Spinner variant="diamond" className="size-4 text-[#e3c47a]" />
              <span>Scanning market...</span>
            </div>
          )}
        </div>

        {/* Row 1 Controls Bar: 3 Beginner Controls + Collapsible Advanced */}
        {tab !== 'manual' && (
          <Card font="normal" className="mx-1.5">
            <CardContent font="normal" className="p-4 space-y-4 text-[10px]">
              <div className="flex flex-wrap items-end gap-x-5 gap-y-4">
                {/* 1. Currency-Agnostic Budget Selector (with Icons) */}
                <div className="flex flex-col gap-2">
                  <Label font="normal" htmlFor="ctl-budget" className="text-[9px] text-[#9c8d77]">
                    Your Budget
                  </Label>
                  <div className="flex flex-wrap items-center gap-3">
                    <Select
                      value={budgetCurrency}
                      onValueChange={(v) => {
                        const next = v as BudgetCurrency;
                        setBudgetCurrency(next);
                        setBudget(BUDGET_PRESETS_BY_CURRENCY[next][1]);
                      }}
                    >
                      <SelectTrigger aria-label="Budget Currency" font="normal" className="w-48 text-[10px]">
                        <SelectValue font="normal" />
                      </SelectTrigger>
                      <SelectContent font="normal">
                        {(['exalt', 'chaos', 'divine'] as BudgetCurrency[]).map((cur) => {
                          const cm = BUDGET_CURRENCY_META[cur];
                          const iconSrc =
                            cur === 'exalt'
                              ? board?.highlights.exalt_icon_src
                              : cur === 'chaos'
                                ? board?.highlights.chaos_icon_src
                                : board?.highlights.divine_icon_src;
                          return (
                            <SelectItem key={cur} value={cur} className="text-[10px]">
                              <span className="inline-flex items-center gap-2">
                                <CurrencyIcon
                                  src={iconSrc}
                                  fallbackText={cm.fallbackChar}
                                  fallbackColor={cm.fallbackColor}
                                />
                                <span>{cm.label}</span>
                              </span>
                            </SelectItem>
                          );
                        })}
                      </SelectContent>
                    </Select>

                    <Input
                      id="ctl-budget"
                      font="normal"
                      type="number"
                      min="0"
                      step="1"
                      placeholder={`Per 1 ${activeCurrencyMeta.short}`}
                      value={budget}
                      onChange={(e) => setBudget(e.target.value)}
                      className="w-28 font-mono text-[10px]"
                    />

                    {budgetPresets.map((preset) => (
                      <Button
                        key={preset}
                        type="button"
                        font="normal"
                        size="sm"
                        variant={budget === preset ? 'default' : 'outline'}
                        onClick={() => setBudget(preset)}
                        className="font-mono text-[9px] px-2.5"
                      >
                        {preset}
                        {activeCurrencyMeta.suffix}
                      </Button>
                    ))}
                    {budget && (
                      <Button
                        type="button"
                        font="normal"
                        size="sm"
                        variant="ghost"
                        onClick={() => setBudget('')}
                        className="text-[9px]"
                      >
                        All
                      </Button>
                    )}
                  </div>
                </div>

                {/* 2. 8bitcn Currency Combobox */}
                {tab === 'opportunities' && (
                  <div className="flex flex-col gap-2 min-w-64 flex-1 max-w-sm">
                    <Label font="normal" className="text-[9px] text-[#9c8d77]">
                      Find Currency / Item
                    </Label>
                    <Combobox
                      options={currencyComboboxOptions}
                      value={query}
                      onChange={setQuery}
                      placeholder="Pick or type currency..."
                      emptyText="No matching currency"
                    />
                  </div>
                )}

                {/* 3. Simple / Advanced Mode Toggle + Refresh */}
                <div className="flex items-center gap-3 ml-auto">
                  <Button
                    type="button"
                    font="normal"
                    size="sm"
                    variant={advancedMode ? 'default' : 'outline'}
                    onClick={() => setAdvancedMode((v) => !v)}
                    className="text-[9px]"
                  >
                    <SlidersHorizontal className="h-3.5 w-3.5" />
                    {advancedMode ? 'Simple View' : 'Advanced'}
                  </Button>
                  <Button
                    type="button"
                    font="normal"
                    size="sm"
                    onClick={() => void load(true)}
                    disabled={loading}
                    className="text-[9px]"
                  >
                    <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} />
                    Refresh
                  </Button>
                </div>
              </div>

              {/* Collapsible Advanced Power-User Controls */}
              {advancedMode && (
                <div className="pt-3 border-t-2 border-[#4a3922] flex flex-wrap items-end gap-x-5 gap-y-4">
                  <div className="flex items-center gap-2.5 h-9 px-1">
                    <Checkbox
                      id="chk-budget"
                      font="normal"
                      checked={budgetCheck}
                      onCheckedChange={(v) => setBudgetCheck(v === true)}
                    />
                    <Label font="normal" htmlFor="chk-budget" className="text-[9px] cursor-pointer">
                      Budget Check
                    </Label>
                  </div>

                  <div className="flex items-center gap-2.5 h-9 px-1">
                    <Checkbox
                      id="chk-thin-walls"
                      font="normal"
                      checked={skipThinWalls}
                      onCheckedChange={(v) => setSkipThinWalls(v === true)}
                    />
                    <Label font="normal" htmlFor="chk-thin-walls" className="text-[9px] cursor-pointer">
                      Skip Thin Walls
                    </Label>
                  </div>

                  <div className="flex flex-col gap-1.5">
                    <span className="text-[9px] text-[#9c8d77]">Max Hops</span>
                    <div className="inline-flex gap-2.5">
                      {HOP_OPTIONS.map((n) => (
                        <Button
                          key={n}
                          type="button"
                          font="normal"
                          size="sm"
                          variant={steps === n ? 'default' : 'outline'}
                          onClick={() => setSteps(n)}
                          className="font-mono w-9 text-[9px]"
                        >
                          {n}
                        </Button>
                      ))}
                    </div>
                  </div>

                  <div className="flex flex-col gap-1.5">
                    <Label font="normal" htmlFor="ctl-min-roi" className="text-[9px] text-[#9c8d77]">
                      Min ROI %
                    </Label>
                    <Input
                      id="ctl-min-roi"
                      font="normal"
                      type="number"
                      min="0"
                      step="0.5"
                      value={minRoi}
                      onChange={(e) => setMinRoi(e.target.value)}
                      className="w-20 font-mono text-[10px]"
                    />
                  </div>

                  <div className="flex flex-col gap-1.5 min-w-44">
                    <Label font="normal" htmlFor="ctl-source" className="text-[9px] text-[#9c8d77]">
                      API Source
                    </Label>
                    <Select value={source} onValueChange={(v) => setSource(v as MarketSource)}>
                      <SelectTrigger id="ctl-source" font="normal" className="w-full text-[9px]">
                        <SelectValue font="normal" />
                      </SelectTrigger>
                      <SelectContent font="normal">
                        {(Object.keys(SOURCE_LABELS) as MarketSource[]).map((k) => (
                          <SelectItem key={k} value={k} className="text-[9px]">
                            {SOURCE_LABELS[k]}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </div>

                  <div className="flex flex-col gap-1.5 min-w-44">
                    <Label font="normal" htmlFor="ctl-strategy" className="text-[9px] text-[#9c8d77]">
                      Flip Strategy
                    </Label>
                    <Select value={strategy} onValueChange={(v) => setStrategy(v as FlipStrategy)}>
                      <SelectTrigger id="ctl-strategy" font="normal" className="w-full text-[9px]">
                        <SelectValue font="normal" />
                      </SelectTrigger>
                      <SelectContent font="normal">
                        {(Object.keys(STRATEGY_LABELS) as FlipStrategy[]).map((k) => (
                          <SelectItem key={k} value={k} className="text-[9px]">
                            {STRATEGY_LABELS[k]}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </div>

                  <div className="flex flex-col gap-1.5 min-w-40">
                    <Label font="normal" htmlFor="ctl-mode" className="text-[9px] text-[#9c8d77]">
                      Pricing Mode
                    </Label>
                    <Select value={mode} onValueChange={(v) => setMode(v as PricingModeFilter)}>
                      <SelectTrigger id="ctl-mode" font="normal" className="w-full text-[9px]">
                        <SelectValue font="normal" />
                      </SelectTrigger>
                      <SelectContent font="normal">
                        {(Object.keys(MODE_LABELS) as PricingModeFilter[]).map((k) => (
                          <SelectItem key={k} value={k} className="text-[9px]">
                            {MODE_LABELS[k]}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </div>
                </div>
              )}
            </CardContent>
          </Card>
        )}

        {/* Row 2 Quick Filters (Only shown in Advanced mode, plus Pinned Flips strip) */}
        {tab === 'opportunities' && advancedMode && (
          <Card font="normal" className="mx-1.5">
            <CardContent font="normal" className="px-4 py-3 flex flex-wrap items-center gap-x-5 gap-y-3 text-[9px]">
              <div className="inline-flex gap-2.5">
                {([
                  ['ALL', 'All Types'],
                  ['spread', 'Spread'],
                  ['arb', 'Cycle Arb'],
                ] as const).map(([k, lbl]) => (
                  <Button
                    key={k}
                    type="button"
                    font="normal"
                    size="sm"
                    variant={kindFilter === k ? 'default' : 'outline'}
                    onClick={() => setKindFilter(k)}
                    className="text-[9px]"
                  >
                    {lbl}
                  </Button>
                ))}
              </div>

              <div className="min-w-44">
                <Select value={categoryFilter} onValueChange={setCategoryFilter}>
                  <SelectTrigger aria-label="Category filter" font="normal" className="w-full text-[9px]">
                    <SelectValue font="normal" />
                  </SelectTrigger>
                  <SelectContent font="normal">
                    <SelectItem value="ALL" className="text-[9px]">All Categories</SelectItem>
                    {availableCategories.map((cat) => (
                      <SelectItem key={cat} value={cat} className="text-[9px]">
                        {formatCategoryLabel(cat)}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>

              <div className="flex items-center gap-2.5">
                <Checkbox
                  id="chk-live-only"
                  font="normal"
                  checked={liveOnly}
                  onCheckedChange={(v) => setLiveOnly(v === true)}
                />
                <Label htmlFor="chk-live-only" font="normal" className="inline-flex items-center gap-1.5 text-[9px] cursor-pointer">
                  <Radio className="h-3.5 w-3.5 text-[#4ade80]" /> Live Only
                </Label>
              </div>

              <div className="flex items-center gap-2.5">
                <Checkbox
                  id="chk-hide-risky"
                  font="normal"
                  checked={hideRisky}
                  onCheckedChange={(v) => setHideRisky(v === true)}
                />
                <Label htmlFor="chk-hide-risky" font="normal" className="inline-flex items-center gap-1.5 text-[9px] cursor-pointer">
                  <ShieldAlert className="h-3.5 w-3.5 text-[#fbbf24]" /> Hide Risky / Dumps
                </Label>
              </div>
            </CardContent>
          </Card>
        )}

        {/* Pinned Active Flips Bar (League-Start QoL) */}
        {tab === 'opportunities' && pinnedFlips.length > 0 && (
          <div className="mx-1.5 flex flex-wrap items-center gap-3 rounded border-2 border-[#c8a96e] bg-[#1a140d] px-4 py-2.5 text-[9px]">
            <span className="text-[#f4d78b] inline-flex items-center gap-1.5 font-bold">
              <Pin className="h-3.5 w-3.5" /> PINNED:
            </span>
            {pinnedFlips.map((pf) => (
              <div
                key={pf.id}
                className="inline-flex items-center gap-2 rounded border border-[#6e552c] bg-[#0e0b08] px-2.5 py-1.5"
              >
                <span className="text-[#ebe0cc]">{pf.label}</span>
                <span className="text-[#9c8d77]">({pf.buySell})</span>
                <span className="text-[#4ade80]">{pf.profitText}</span>
                <button
                  type="button"
                  title="Unpin flip"
                  onClick={() => savePins(pinnedFlips.filter((p) => p.id !== pf.id))}
                  className="text-[#9c8d77] hover:text-[#f87171] cursor-pointer"
                >
                  <X className="h-3 w-3" />
                </button>
              </div>
            ))}
          </div>
        )}

        {error && (
          <div className="mx-1.5 rounded border-2 border-[#f87171]/60 bg-[#220e0e] px-4 py-2.5 text-xs text-[#f87171]">
            {error}
          </div>
        )}

        {tab === 'manual' ? (
          <ManualBook />
        ) : tab === 'coverage' ? (
          <LiveCoveragePanel
            liveBooks={liveBooks}
            staleWantedLegs={board?.stale_wanted_legs ?? []}
            onRejectBook={handleRejectBook}
          />
        ) : (
          <>
            {/* Highlights */}
            {!isCompact && (
              <div className="grid grid-cols-1 md:grid-cols-2 gap-5 px-1.5 text-xs">
                <Card font="normal">
                  <CardHeader font="retro" className="pb-2">
                    <CardTitle font="retro" className="flex items-center gap-2 text-xs text-[#e3c47a]">
                      <Flame className="h-4 w-4 text-[#4ade80] shrink-0" /> Volume Surges
                    </CardTitle>
                  </CardHeader>
                  <CardContent font="normal" className="flex flex-wrap gap-2.5">
                    {surges.length > 0 ? (
                      surges.map((s) => (
                        <Button
                          key={s.label}
                          type="button"
                          font="normal"
                          size="sm"
                          variant="outline"
                          onClick={() => setQuery(s.item)}
                          title={`Click to filter by ${s.item}`}
                        >
                          <span>{s.label}</span>
                          <strong className="font-mono text-[#4ade80]">{s.surge_mult}×</strong>
                          <span className="font-mono text-[#9c8d77]">({s.vol_div} Div/h)</span>
                        </Button>
                      ))
                    ) : (
                      <span className="text-[#9c8d77]">
                        Collecting hourly baselines for volume surges...
                      </span>
                    )}
                  </CardContent>
                </Card>

                <Card font="normal">
                  <CardHeader font="retro" className="pb-2">
                    <CardTitle font="retro" className="flex items-center gap-2 text-xs text-[#e3c47a]">
                      <TrendingDown className="h-4 w-4 text-[#f87171] shrink-0" /> Dumping Watch (&gt;5% Drop)
                    </CardTitle>
                  </CardHeader>
                  <CardContent font="normal" className="flex flex-wrap gap-3">
                    {(board?.highlights.dumping_watch ?? []).length > 0 ? (
                      board!.highlights.dumping_watch.map(([name, drop]) => (
                        <Badge
                          key={name}
                          font="normal"
                          variant="destructive"
                          className="cursor-pointer px-2.5 py-1 text-xs"
                          onClick={() => setQuery(name)}
                        >
                          {name} <strong className="font-mono ml-1">{drop}%</strong>
                        </Badge>
                      ))
                    ) : (
                      <span className="text-[#9c8d77]">None dropping &gt;5%</span>
                    )}
                  </CardContent>
                </Card>
              </div>
            )}

            {/* Signal Legend (Advanced mode only) */}
            {advancedMode && <SignalLegend />}

            {/* Opportunities Table inside full-width 8bit Card */}
            <Card font="normal" className="mx-1.5">
              <CardContent font="normal" className="p-3">
                <div className="overflow-x-auto">
                  <Table font="normal" variant="borderless" className="w-full text-[10px]">
                    <TableHeader>
                      <TableRow className="text-[#e3c47a] text-[9px]">
                        {!advancedMode ? (
                          <>
                            <TableHead className="py-3 px-3">Item</TableHead>
                            <TableHead className="py-3 px-3">Buy &rarr; Sell</TableHead>
                            <TableHead className="py-3 px-3">
                              <button
                                type="button"
                                onClick={() => handleSort('profit')}
                                className={`inline-flex items-center gap-1 cursor-pointer ${sortKey === 'profit' ? 'text-[#fff1cc]' : ''}`}
                              >
                                Est. Profit <ArrowUpDown className="h-3 w-3 opacity-70" />
                              </button>
                            </TableHead>
                            <TableHead className="py-3 px-3">Speed</TableHead>
                            <TableHead className="py-3 px-3">Safety</TableHead>
                            <TableHead className="py-3 px-3 text-right">Pin</TableHead>
                          </>
                        ) : (
                          <>
                            <TableHead className="w-10">#</TableHead>
                            <TableHead>Pair / Route</TableHead>
                            <TableHead>Data</TableHead>
                            <TableHead>
                              <button
                                type="button"
                                onClick={() => handleSort('roi_pct')}
                                className={`inline-flex items-center gap-1 cursor-pointer ${sortKey === 'roi_pct' ? 'text-[#fff1cc]' : ''}`}
                              >
                                ROI % <ArrowUpDown className="h-3 w-3 opacity-70" />
                              </button>
                            </TableHead>
                            <TableHead>
                              <button
                                type="button"
                                onClick={() => handleSort('profit')}
                                className={`inline-flex items-center gap-1 cursor-pointer ${sortKey === 'profit' ? 'text-[#fff1cc]' : ''}`}
                              >
                                {hasBudget ? `Est (${activeCurrencyMeta.short})` : 'Per Unit'}{' '}
                                <ArrowUpDown className="h-3 w-3 opacity-70" />
                              </button>
                            </TableHead>
                            <TableHead>
                              <button
                                type="button"
                                onClick={() => handleSort('safe_cap')}
                                className={`inline-flex items-center gap-1 cursor-pointer ${sortKey === 'safe_cap' ? 'text-[#fff1cc]' : ''}`}
                              >
                                Safe Cap <ArrowUpDown className="h-3 w-3 opacity-70" />
                              </button>
                            </TableHead>
                            {!isCompact && <TableHead>24h</TableHead>}
                            <TableHead>
                              <button
                                type="button"
                                onClick={() => handleSort('persist')}
                                className={`inline-flex items-center gap-1 cursor-pointer ${sortKey === 'persist' ? 'text-[#fff1cc]' : ''}`}
                              >
                                Persist <ArrowUpDown className="h-3 w-3 opacity-70" />
                              </button>
                            </TableHead>
                            <TableHead>
                              <button
                                type="button"
                                onClick={() => handleSort('winrate')}
                                className={`inline-flex items-center gap-1 cursor-pointer ${sortKey === 'winrate' ? 'text-[#fff1cc]' : ''}`}
                              >
                                Winrate <ArrowUpDown className="h-3 w-3 opacity-70" />
                              </button>
                            </TableHead>
                            <TableHead>Signals</TableHead>
                            <TableHead className="text-right">Claim</TableHead>
                          </>
                        )}
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {pagedOpps.length === 0 ? (
                        <TableRow>
                          <TableCell colSpan={!advancedMode ? 6 : isCompact ? 10 : 11} className="py-8 text-center text-[#9c8d77]">
                            No matching opportunities found. Try adjusting filters or budget.
                          </TableCell>
                        </TableRow>
                      ) : (
                        pagedOpps.map((o, idx) => {
                          const rowNum = (safePage - 1) * PAGE_SIZE + idx + 1;
                          const label =
                            o.kind === 'spread' && o.path.length >= 2
                              ? `${o.path[1]} / ${o.path[0]}`
                              : o.path.join(' \u2192 ');
                          const claim = claimMap.get(o.opportunity_id);
                          const isMine =
                            claim?.claimed_by?.toLowerCase() === currentUser.trim().toLowerCase();
                          const claimColor = claim?.claimed_by_color || '#fbbf24';
                          const isPinned = pinnedFlips.some((p) => p.id === o.opportunity_id);
                          const safetyGrade = o.safety_grade || 'CAUTION';
                          const safetyClass =
                            safetyGrade === 'SAFE'
                              ? 'bg-emerald-900/80 border-emerald-600 text-emerald-200'
                              : safetyGrade === 'RISKY'
                                ? 'bg-red-900/80 border-red-600 text-red-200'
                                : 'bg-amber-900/80 border-amber-600 text-amber-200';
                          const speedLabel = o.speed_label || 'MED';

                          if (!advancedMode) {
                            return (
                              <TableRow
                                key={`${o.opportunity_id}-${rowNum}`}
                                onClick={() => setSelectedOppId(o.opportunity_id)}
                                className="cursor-pointer hover:bg-[#231b13]/80"
                              >
                                <TableCell className="py-3 px-3">
                                  <div className="flex items-center gap-2.5 font-semibold whitespace-nowrap">
                                    {o.icon_src && (
                                      <img
                                        src={o.icon_src}
                                        alt=""
                                        className="h-6 w-6 rounded bg-[#0d0b09] border border-[#4a3922] shrink-0"
                                      />
                                    )}
                                    <span>{label}</span>
                                    {o.has_live_override && (
                                      <Badge
                                        font="normal"
                                        className="bg-emerald-800 border-emerald-700 text-emerald-100 text-[8px] px-1.5 py-0.5"
                                      >
                                        LIVE
                                      </Badge>
                                    )}
                                    {claim && (
                                      <Badge
                                        font="normal"
                                        variant="secondary"
                                        style={{ color: claimColor }}
                                        className="text-[8px] px-1.5 py-0.5"
                                      >
                                        {claim.claimed_by}
                                      </Badge>
                                    )}
                                  </div>
                                </TableCell>
                                <TableCell className="py-3 px-3 font-mono text-[#c7b89e] whitespace-nowrap">
                                  {formatBuySell(o)}
                                </TableCell>
                                <TableCell className="py-3 px-3 font-mono whitespace-nowrap">
                                  <span className="font-bold text-[#e3c47a]">
                                    {formatProfitInSelectedCurrency(o)}
                                  </span>{' '}
                                  <span className="text-[#4ade80] text-[9px]">
                                    (+{o.roi_pct.toFixed(1)}%)
                                  </span>
                                </TableCell>
                                <TableCell className="py-3 px-3 whitespace-nowrap">
                                  <Badge font="normal" variant="outline" className="text-[8px] px-1.5 py-0.5">
                                    {speedLabel}
                                  </Badge>
                                </TableCell>
                                <TableCell className="py-3 px-3 whitespace-nowrap">
                                  <Tooltip>
                                    <TooltipTrigger asChild>
                                      <span className="inline-flex">
                                        <Badge
                                          font="normal"
                                          className={`text-[8px] px-1.5 py-0.5 border ${safetyClass}`}
                                        >
                                          {safetyGrade}
                                        </Badge>
                                      </span>
                                    </TooltipTrigger>
                                    {o.safety_reason && (
                                      <TooltipContent font="normal" className="max-w-xs text-[9px]">
                                        {o.safety_reason}
                                      </TooltipContent>
                                    )}
                                  </Tooltip>
                                </TableCell>
                                <TableCell
                                  className="py-3 px-3 text-right"
                                  onClick={(e) => {
                                    e.stopPropagation();
                                    handleTogglePin(o);
                                  }}
                                >
                                  <Button
                                    type="button"
                                    font="normal"
                                    size="sm"
                                    variant={isPinned ? 'default' : 'outline'}
                                    className="text-[8px] px-2"
                                  >
                                    <Pin className="h-3 w-3" />
                                    {isPinned ? 'Pinned' : 'Pin'}
                                  </Button>
                                </TableCell>
                              </TableRow>
                            );
                          }

                          const winColor =
                            o.trend_winrate_pct >= 75
                              ? 'text-[#4ade80]'
                              : o.trend_winrate_pct >= 55
                                ? 'text-[#fbbf24]'
                                : 'text-[#f87171]';
                          return (
                            <TableRow
                              key={`${o.opportunity_id}-${rowNum}`}
                              onClick={() => setSelectedOppId(o.opportunity_id)}
                              className="cursor-pointer hover:bg-[#231b13]/80"
                            >
                              <TableCell className="font-bold text-[#e3c47a] font-mono">
                                {rowNum}
                              </TableCell>
                              <TableCell>
                                <div className="flex items-center gap-2 font-semibold whitespace-nowrap">
                                  {o.icon_src && (
                                    <img
                                      src={o.icon_src}
                                      alt=""
                                      className="h-6 w-6 rounded bg-[#0d0b09] border border-[#4a3922] shrink-0"
                                    />
                                  )}
                                  <span>{label}</span>
                                </div>
                              </TableCell>
                              <TableCell>
                                {o.has_live_override ? (
                                  <Badge
                                    font="normal"
                                    className="bg-emerald-800 border-emerald-700 text-emerald-100 text-[9px]"
                                  >
                                    <CheckCircle2 className="h-3 w-3 mr-1" /> LIVE
                                  </Badge>
                                ) : (
                                  <Badge font="normal" variant="secondary" className="text-[9px]">
                                    {o.kind === 'spread' ? 'Limit' : 'VWAP'}
                                  </Badge>
                                )}
                              </TableCell>
                              <TableCell className="font-bold text-[#4ade80] font-mono whitespace-nowrap">
                                +{o.roi_pct.toFixed(2)}%
                              </TableCell>
                              <TableCell className="font-bold text-[#e3c47a] font-mono whitespace-nowrap">
                                {formatProfitInSelectedCurrency(o)}
                              </TableCell>
                              <TableCell className="font-mono whitespace-nowrap">
                                {o.max_safe_cap_div.toFixed(0)} Div/h
                              </TableCell>
                              {!isCompact && (
                                <TableCell>
                                  <Sparkline values={o.sparkline} />
                                </TableCell>
                              )}
                              <TableCell className="whitespace-nowrap">
                                {o.persistence_hits}/{o.persistence_window}{' '}
                                <span className="text-[#9c8d77]">({o.spread_trend})</span>
                              </TableCell>
                              <TableCell className={`font-bold font-mono ${winColor}`}>
                                {o.trend_winrate_pct.toFixed(0)}%
                              </TableCell>
                              <TableCell>
                                <div className="flex flex-wrap gap-2.5">
                                  {o.signals.map((sig) => {
                                    const key = sig.toUpperCase();
                                    const meta = SIGNAL_META[key];
                                    return (
                                      <Tooltip key={sig}>
                                        <TooltipTrigger asChild>
                                          <span className="inline-flex">
                                            <Badge
                                              font="normal"
                                              variant={meta?.variant ?? 'default'}
                                              className={`text-[9px] font-bold px-1.5 py-0.5 ${meta?.colorClass ?? ''}`}
                                            >
                                              {key}
                                            </Badge>
                                          </span>
                                        </TooltipTrigger>
                                        {meta && (
                                          <TooltipContent font="normal" className="max-w-xs text-[9px]">
                                            <strong>{key}:</strong> {meta.desc}
                                          </TooltipContent>
                                        )}
                                      </Tooltip>
                                    );
                                  })}
                                  {!o.whole_units_valid && (
                                    <Tooltip>
                                      <TooltipTrigger asChild>
                                        <span className="inline-flex">
                                          <Badge
                                            font="normal"
                                            variant="outline"
                                            className="text-[9px] px-1.5 py-0.5 text-amber-300 border-amber-600"
                                          >
                                            &lt;1u
                                          </Badge>
                                        </span>
                                      </TooltipTrigger>
                                      <TooltipContent font="normal" className="max-w-xs text-[9px]">
                                        <strong>&lt;1u:</strong> {SIGNAL_META['<1u'].desc}
                                      </TooltipContent>
                                    </Tooltip>
                                  )}
                                </div>
                              </TableCell>
                              <TableCell
                                className="text-right"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  void handleToggleClaim(o.opportunity_id);
                                }}
                              >
                                <Button
                                  type="button"
                                  font="normal"
                                  size="sm"
                                  variant={claim ? 'secondary' : 'outline'}
                                  style={claim ? { color: claimColor } : undefined}
                                >
                                  {claim ? (
                                    <>
                                      <span
                                        style={{ backgroundColor: claimColor }}
                                        className="h-2 w-2 rounded-none"
                                      />
                                      <Lock className="h-3 w-3" /> {claim.claimed_by}
                                      {isMine ? ' (You)' : ''}
                                    </>
                                  ) : (
                                    <>
                                      <Unlock className="h-3 w-3" /> Claim
                                    </>
                                  )}
                                </Button>
                              </TableCell>
                            </TableRow>
                          );
                        })
                      )}
                    </TableBody>
                  </Table>
                </div>

                {/* Pagination */}
                {totalPages > 1 && (
                  <div className="flex flex-wrap items-center justify-between gap-3 border-t-2 border-[#4a3922] pt-3 mt-2 px-2 text-xs text-[#9c8d77]">
                    <span>
                      Page <strong className="text-[#ebe0cc]">{safePage}</strong> of{' '}
                      <strong className="text-[#ebe0cc]">{totalPages}</strong> ({filteredAndSorted.length} total)
                    </span>
                    <Pagination
                      font="normal"
                      page={safePage}
                      pageCount={totalPages}
                      onPageChange={(nextPage) => setPage(nextPage)}
                      className="w-auto mx-0"
                    >
                      <PaginationContent font="normal">
                        <PaginationItem font="normal">
                          <PaginationPrevious font="normal" />
                        </PaginationItem>
                        {visiblePageNumbers.map((p) => (
                          <PaginationItem key={p} font="normal">
                            <PaginationLink font="normal" page={p}>
                              {p}
                            </PaginationLink>
                          </PaginationItem>
                        ))}
                        <PaginationItem font="normal">
                          <PaginationNext font="normal" />
                        </PaginationItem>
                      </PaginationContent>
                    </Pagination>
                  </div>
                )}
              </CardContent>
            </Card>
          </>
        )}
      </main>

      <OpportunityDrawer
        opportunity={selectedOpp}
        claim={selectedOpp ? (claimMap.get(selectedOpp.opportunity_id) ?? null) : null}
        currentUser={currentUser}
        strategy={strategy}
        budgetDiv={board?.budget_div ?? null}
        budgetCurrency={budgetCurrency}
        divineToExalt={divEx}
        chaosToExalt={chaosEx}
        onStrategyChange={setStrategy}
        onClose={() => setSelectedOppId(null)}
        onToggleClaim={(id) => void handleToggleClaim(id)}
      />
    </div>
  );
}
