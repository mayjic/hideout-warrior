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
import { Avatar, AvatarFallback } from '@/components/ui/avatar';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Checkbox } from '@/components/ui/checkbox';
import { Combobox, type ComboboxOption } from '@/components/ui/combobox';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import {
  Pagination,
  PaginationContent,
  PaginationItem,
  PaginationLink,
  PaginationNext,
  PaginationPrevious,
} from '@/components/ui/pagination';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import { Spinner } from '@/components/ui/spinner';
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { LiveCoveragePanel } from './components/LiveCoveragePanel';
import { ManualBook } from './components/ManualBook';
import { OpportunityDrawer } from './components/OpportunityDrawer';
import { SIGNAL_META, SignalLegend } from './components/SignalLegend';
import { Sparkline } from './components/Sparkline';
import {
  fetchBoard,
  fetchLeagues,
  fetchMe,
  getSavedNickname,
  rejectLiveBook,
  setSavedNickname,
  toggleClaim,
  updateProfile,
} from './lib/api';
import { formatCategoryLabel } from './lib/categories';
import { useObsidianTheme } from './lib/theme';
import brandIcon from './assets/icon.jpg';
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
const LEAGUE_KEY = 'hw_league';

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
  divine: { label: 'Divine Orb', short: 'Div', suffix: 'd', fallbackColor: '#e0b85c', fallbackChar: 'D' },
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
  const [theme, setTheme] = useObsidianTheme();

  const isCompact = useMemo(() => {
    try {
      return new URLSearchParams(window.location.search).get('compact') === '1';
    } catch {
      return false;
    }
  }, []);

  const PAGE_SIZE = isCompact ? 10 : 15;

  const [tab, setTab] = useState<TabKey>('opportunities');
  const [leagues, setLeagues] = useState<string[]>(['Standard']);
  const [league, setLeague] = useState<string>(() => {
    try {
      const fromUrl = new URLSearchParams(window.location.search).get('league');
      if (fromUrl && fromUrl.trim()) return fromUrl.trim();
      return localStorage.getItem(LEAGUE_KEY) || '';
    } catch {
      return '';
    }
  });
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
  const [serverVersion, setServerVersion] = useState<string | null>(null);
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
    fetchLeagues()
      .then((res) => {
        const list = res.leagues?.length ? res.leagues : ['Standard'];
        setLeague((prev) => {
          const next = prev || res.default_league || list[0] || 'Standard';
          if (!list.includes(next)) {
            setLeagues([next, ...list]);
          } else {
            setLeagues(list);
          }
          return next;
        });
      })
      .catch(() => {});

    fetchMe()
      .then((res) => {
        if (res.version) {
          setServerVersion(res.version);
        }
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

  useEffect(() => {
    if (!league) return;
    try {
      localStorage.setItem(LEAGUE_KEY, league);
    } catch {
      // ignore storage errors
    }
  }, [league]);

  const load = useCallback(
    async (refresh = false) => {
      setLoading(true);
      setError(null);
      try {
        const data = await fetchBoard({
          league: league || undefined,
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
    [league, source, strategy, mode, steps, budget, budgetCurrency, budgetCheck, skipThinWalls, minRoi, query],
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
      return `${buyRatio} \u2192 ${sellRatio}`;
    }
    return o.leg_summaries[0] || o.path.join(' \u2192 ');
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
      o.kind === 'spread' && o.path.length >= 2 ? `${o.path[1]} / ${o.path[0]}` : o.path.join(' \u2192 ');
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
    <div className="min-h-screen text-[var(--text-primary)]">
      {/* Normal-flow Sticky Header (Zero overlap) */}
      <header className="sticky top-0 z-30 border-b-[3px] border-[var(--obsidian-rim)] bg-[rgba(10,11,15,0.94)] backdrop-blur-md shadow-[0_8px_26px_rgba(0,0,0,0.78)]">
        <div
          className={`mx-auto flex max-w-[1360px] flex-col gap-2.5 ${
            isCompact ? 'px-4 pt-2.5' : 'px-6 pt-3'
          }`}
        >
          {/* Row 1: Silver Brand Icon + Status + Meta + Theme Switcher + Profile */}
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-3">
              <div
                title="Hideout Warrior"
                className="grid h-10 w-10 shrink-0 place-items-center overflow-hidden rounded-[8px] border-[1.5px] border-[var(--obsidian-edge)] bg-[#090a0e] shadow-[0_2px_8px_rgba(0,0,0,0.7),inset_0_1px_0_rgba(255,255,255,0.14)]"
              >
                <img
                  src={brandIcon}
                  alt="Hideout Warrior"
                  className="h-9 w-9 object-contain grayscale brightness-125 contrast-125 mix-blend-lighten"
                />
              </div>

              <Badge variant={wsConnected ? 'success' : 'secondary'}>
                {wsConnected ? <Wifi className="h-3 w-3" /> : <WifiOff className="h-3 w-3" />}
                {wsConnected ? 'Live' : 'Offline'}
              </Badge>

              <div className="flex items-center gap-1.5">
                <span className="text-xs text-[var(--text-secondary)]">League:</span>
                <Select
                  value={league || board?.league || leagues[0] || 'Standard'}
                  onValueChange={(v) => setLeague(v)}
                >
                  <SelectTrigger aria-label="Select League" className="h-7 w-auto min-w-32 px-2.5 text-xs">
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

              <p className="text-xs text-[var(--text-secondary)]">
                {board ? (
                  <>
                    Source: <strong className="text-[var(--silver-bright)]">{board.source.toUpperCase()}</strong> &bull;{' '}
                    <span className="font-mono">{board.updated_utc}</span> &bull;{' '}
                    <span className="font-mono text-[var(--text-muted)]">v{__APP_VERSION__}</span>
                  </>
                ) : (
                  'Loading market snapshot...'
                )}
              </p>
            </div>

            <div className="flex flex-wrap items-center gap-2.5">
              {/* Theme Switcher */}
              <div
                role="group"
                aria-label="Color theme switcher"
                className="obsidian-recess inline-flex items-center gap-1 p-1"
              >
                <span className="px-1.5 text-[10px] font-semibold uppercase tracking-wider text-[var(--text-muted)]">
                  Theme:
                </span>
                <button
                  type="button"
                  onClick={() => setTheme('gold')}
                  className={`inline-flex items-center gap-1.5 rounded-[5px] border px-2.5 py-1 text-xs font-semibold cursor-pointer transition-all ${
                    theme === 'gold'
                      ? 'border-[var(--accent-dim)] bg-[var(--obsidian-hover)] text-[var(--silver-bright)] shadow-[0_0_8px_var(--accent-glow)]'
                      : 'border-transparent text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
                  }`}
                >
                  <span className="h-2 w-2 rounded-full bg-[#f5d88c]" />
                  Obsidian &amp; Gold
                </button>
                <button
                  type="button"
                  onClick={() => setTheme('arcane')}
                  className={`inline-flex items-center gap-1.5 rounded-[5px] border px-2.5 py-1 text-xs font-semibold cursor-pointer transition-all ${
                    theme === 'arcane'
                      ? 'border-[var(--accent-dim)] bg-[var(--obsidian-hover)] text-[var(--silver-bright)] shadow-[0_0_8px_var(--accent-glow)]'
                      : 'border-transparent text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
                  }`}
                >
                  <span
                    className="h-2 w-2 rounded-full"
                    style={{ background: 'linear-gradient(135deg, #60a5fa, #c084fc)' }}
                  />
                  Obsidian &amp; Arcane
                </button>
              </div>

              {/* Trader Profile */}
              <DropdownMenu>
                <DropdownMenuTrigger asChild>
                  <Button
                    type="button"
                    size="sm"
                    className="gap-2 h-8"
                    title="Customize your IP-bound trader name & claim badge color"
                  >
                    <Avatar className="h-5 w-5 border-none">
                      <AvatarFallback
                        style={{ backgroundColor: userColor, color: '#090a0e' }}
                        className="text-[10px] font-bold"
                      >
                        {initials}
                      </AvatarFallback>
                    </Avatar>
                    <span>{currentUser}</span>
                  </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end" className="w-72 p-3">
                  <DropdownMenuLabel className="font-display text-xs text-[var(--accent-bright)] flex items-center justify-between">
                    <span>Trader Profile</span>
                    <span className="font-mono text-[11px] font-normal text-[var(--text-secondary)]">
                      {identity.ip ? `IP: ${identity.ip}` : 'Local'}
                    </span>
                  </DropdownMenuLabel>
                  <DropdownMenuSeparator />
                  <form onSubmit={handleSaveProfile} className="space-y-3 p-1.5">
                    <div className="space-y-1.5">
                      <Label htmlFor="prof-nick">Display Name (Claims &amp; OCR)</Label>
                      <Input
                        id="prof-nick"
                        value={nickDraft}
                        onChange={(e) => setNickDraft(e.target.value)}
                        maxLength={28}
                      />
                    </div>
                    <div className="space-y-1.5">
                      <span className="text-[11px] font-semibold uppercase tracking-wider text-[var(--text-secondary)] block">
                        Claim Badge Color
                      </span>
                      <div className="flex flex-wrap gap-2">
                        {profileColors.map((col) => (
                          <button
                            key={col}
                            type="button"
                            onClick={() => setColorDraft(col)}
                            style={{ backgroundColor: col }}
                            className={`h-5 w-5 rounded-[4px] border-2 cursor-pointer transition-transform ${
                              colorDraft === col
                                ? 'border-white scale-110'
                                : 'border-black/60 opacity-80 hover:opacity-100'
                            }`}
                          />
                        ))}
                      </div>
                    </div>
                    <div className="flex justify-end pt-1">
                      <Button type="submit" variant="primary" size="sm" disabled={savingProfile}>
                        {savingProfile ? 'Saving...' : 'Save Profile'}
                      </Button>
                    </div>
                  </form>
                </DropdownMenuContent>
              </DropdownMenu>
            </div>
          </div>

          {/* Row 2: Recessed Ticker Bar */}
          <div className="obsidian-recess flex flex-wrap items-center justify-between gap-3 px-3.5 py-1.5 text-xs">
            <div className="flex flex-wrap items-center gap-5">
              <span className="inline-flex items-center gap-1.5 text-[var(--text-secondary)]">
                <CurrencyIcon
                  src={board?.highlights.divine_icon_src}
                  fallbackText="D"
                  fallbackColor="#e0b85c"
                />
                <span>1 Div =</span>
                <strong className="font-mono text-[var(--silver-bright)]">
                  {board?.highlights.divine_to_exalt ?? '--'} Ex
                </strong>
                {divExChange !== null && divExChange !== 0 && (
                  <span
                    className={`font-mono text-[11px] ${
                      divExChange > 0 ? 'text-[var(--green)]' : 'text-[var(--red)]'
                    }`}
                  >
                    ({divExChange > 0 ? '+' : ''}
                    {divExChange}%)
                  </span>
                )}
              </span>

              <span className="inline-flex items-center gap-1.5 text-[var(--text-secondary)]">
                <CurrencyIcon
                  src={board?.highlights.chaos_icon_src}
                  fallbackText="C"
                  fallbackColor="#38bdf8"
                />
                <span>1 Chaos =</span>
                <strong className="font-mono text-[var(--silver-bright)]">
                  {board?.highlights.chaos_to_exalt ?? '--'} Ex
                </strong>
                {divExChange !== null && divExChange !== 0 && (
                  <span
                    className={`font-mono text-[11px] ${
                      divExChange > 0 ? 'text-[var(--green)]' : 'text-[var(--red)]'
                    }`}
                  >
                    ({divExChange > 0 ? '+' : ''}
                    {divExChange}%)
                  </span>
                )}
              </span>
            </div>

            <span className="font-mono text-[var(--text-secondary)]">
              {filteredAndSorted.length} / {rawOpps.length} opps
            </span>
          </div>

          {/* Row 3: Tab Bar */}
          <div className="flex items-center justify-between gap-3">
            <nav className="flex items-center gap-1.5" aria-label="Primary sections">
              {(
                [
                  ['opportunities', 'Opportunities', String(filteredAndSorted.length), Activity],
                  ['coverage', 'Live Coverage', `${freshCount} fresh`, Radio],
                  ['manual', 'Manual Book', null, BookOpen],
                ] as const
              ).map(([key, label, count, Icon]) => {
                const active = tab === key;
                return (
                  <button
                    key={key}
                    type="button"
                    onClick={() => setTab(key)}
                    className={`inline-flex items-center gap-2 rounded-t-[6px] border-b-[3px] px-3.5 py-2 text-sm font-semibold cursor-pointer transition-colors ${
                      active
                        ? 'border-b-[var(--accent)] bg-[rgba(255,255,255,0.05)] text-[var(--silver-bright)]'
                        : 'border-b-transparent text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[rgba(255,255,255,0.03)]'
                    }`}
                  >
                    <Icon
                      className={`h-3.5 w-3.5 ${
                        key === 'coverage' ? 'text-[var(--green)]' : ''
                      }`}
                    />
                    <span>{label}</span>
                    {count !== null && (
                      <span
                        className={`rounded-full border px-2 py-0.5 font-mono text-[11px] ${
                          active
                            ? 'border-[var(--accent-dim)] bg-[var(--obsidian-recess)] text-[var(--accent-bright)]'
                            : 'border-[var(--obsidian-edge)] bg-[var(--obsidian-recess)] text-[var(--text-secondary)]'
                        }`}
                      >
                        {count}
                      </span>
                    )}
                  </button>
                );
              })}
            </nav>

            {loading && (
              <div className="flex items-center gap-2 text-xs text-[var(--accent-bright)] pb-1">
                <Spinner />
                <span>Scanning market...</span>
              </div>
            )}
          </div>
        </div>
      </header>

      <main className={`mx-auto max-w-[1360px] ${isCompact ? 'p-4 space-y-4' : 'p-6 space-y-5'}`}>
        {serverVersion && serverVersion !== __APP_VERSION__ && (
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-[8px] border border-amber-500/60 bg-amber-950/40 px-4 py-2.5 text-xs text-amber-200">
            <span>
              UI version mismatch (browser <strong>v{__APP_VERSION__}</strong> vs server{' '}
              <strong>v{serverVersion}</strong>). Reload to load the latest frontend bundle.
            </span>
            <Button
              type="button"
              size="sm"
              variant="primary"
              onClick={() => window.location.reload()}
            >
              Reload UI
            </Button>
          </div>
        )}
        {/* Controls Bar */}
        {tab !== 'manual' && (
          <Card>
            <CardContent className="p-5 sm:px-6 space-y-4">
              <div className="flex flex-wrap items-end justify-between gap-4">
                {/* 1. Budget Selector + Segmented Presets */}
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="ctl-budget">Your Budget</Label>
                  <div className="flex flex-wrap items-center gap-2">
                    <Select
                      value={budgetCurrency}
                      onValueChange={(v) => {
                        const next = v as BudgetCurrency;
                        setBudgetCurrency(next);
                        setBudget(BUDGET_PRESETS_BY_CURRENCY[next][1]);
                      }}
                    >
                      <SelectTrigger aria-label="Budget Currency" className="w-40">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        {(['exalt', 'chaos', 'divine'] as BudgetCurrency[]).map((cur) => {
                          const cm = BUDGET_CURRENCY_META[cur];
                          const iconSrc =
                            cur === 'exalt'
                              ? board?.highlights.exalt_icon_src
                              : cur === 'chaos'
                                ? board?.highlights.chaos_icon_src
                                : board?.highlights.divine_icon_src;
                          return (
                            <SelectItem key={cur} value={cur}>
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
                      type="number"
                      min="0"
                      step="1"
                      placeholder={`Per 1 ${activeCurrencyMeta.short}`}
                      value={budget}
                      onChange={(e) => setBudget(e.target.value)}
                      className="w-24 font-mono"
                    />

                    <div
                      role="group"
                      aria-label="Budget presets"
                      className="obsidian-recess inline-flex h-9 overflow-hidden"
                    >
                      {budgetPresets.map((preset) => {
                        const active = budget === preset;
                        return (
                          <button
                            key={preset}
                            type="button"
                            onClick={() => setBudget(preset)}
                            style={active ? { background: 'var(--seg-active-bg)' } : undefined}
                            className={`border-r border-[var(--obsidian-rim)] px-2.5 font-mono text-xs cursor-pointer transition-colors ${
                              active
                                ? 'font-semibold text-white'
                                : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-white/5'
                            }`}
                          >
                            {preset}
                            {activeCurrencyMeta.suffix}
                          </button>
                        );
                      })}
                      <button
                        type="button"
                        onClick={() => setBudget('')}
                        style={!budget ? { background: 'var(--seg-active-bg)' } : undefined}
                        className={`px-2.5 font-mono text-xs cursor-pointer transition-colors ${
                          !budget
                            ? 'font-semibold text-white'
                            : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-white/5'
                        }`}
                      >
                        All
                      </button>
                    </div>
                  </div>
                </div>

                {/* 2. Currency Combobox */}
                {tab === 'opportunities' && (
                  <div className="flex flex-col gap-1.5 min-w-60 flex-1 max-w-md">
                    <Label>Find Currency / Item</Label>
                    <Combobox
                      options={currencyComboboxOptions}
                      value={query}
                      onChange={setQuery}
                      placeholder="Pick or type currency..."
                      emptyText="No matching currency"
                    />
                  </div>
                )}

                {/* 3. Advanced & Refresh */}
                <div className="flex items-center gap-2.5 ml-auto">
                  <Button
                    type="button"
                    variant={advancedMode ? 'primary' : 'default'}
                    onClick={() => setAdvancedMode((v) => !v)}
                  >
                    <SlidersHorizontal className="h-3.5 w-3.5" />
                    {advancedMode ? 'Simple View' : 'Advanced'}
                  </Button>
                  <Button
                    type="button"
                    variant="primary"
                    onClick={() => void load(true)}
                    disabled={loading}
                  >
                    <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} />
                    Refresh
                  </Button>
                </div>
              </div>

              {/* Collapsible Advanced Power-User Controls */}
              {advancedMode && (
                <div className="pt-4 border-t border-[var(--obsidian-rim)] flex flex-wrap items-end gap-x-5 gap-y-4">
                  <div className="flex items-center gap-2 h-9">
                    <Checkbox
                      id="chk-budget"
                      checked={budgetCheck}
                      onCheckedChange={(v) => setBudgetCheck(v === true)}
                    />
                    <Label htmlFor="chk-budget" className="cursor-pointer normal-case text-xs">
                      Budget Check
                    </Label>
                  </div>

                  <div className="flex items-center gap-2 h-9">
                    <Checkbox
                      id="chk-thin-walls"
                      checked={skipThinWalls}
                      onCheckedChange={(v) => setSkipThinWalls(v === true)}
                    />
                    <Label htmlFor="chk-thin-walls" className="cursor-pointer normal-case text-xs">
                      Skip Thin Walls
                    </Label>
                  </div>

                  <div className="flex flex-col gap-1.5">
                    <span className="text-[11px] font-semibold uppercase tracking-wider text-[var(--text-secondary)]">
                      Max Hops
                    </span>
                    <div className="inline-flex gap-1.5">
                      {HOP_OPTIONS.map((n) => (
                        <Button
                          key={n}
                          type="button"
                          size="sm"
                          variant={steps === n ? 'primary' : 'secondary'}
                          onClick={() => setSteps(n)}
                          className="font-mono w-8 h-9"
                        >
                          {n}
                        </Button>
                      ))}
                    </div>
                  </div>

                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="ctl-min-roi">Min ROI %</Label>
                    <Input
                      id="ctl-min-roi"
                      type="number"
                      min="0"
                      step="0.5"
                      value={minRoi}
                      onChange={(e) => setMinRoi(e.target.value)}
                      className="w-20 font-mono"
                    />
                  </div>

                  <div className="flex flex-col gap-1.5 min-w-44">
                    <Label htmlFor="ctl-source">API Source</Label>
                    <Select value={source} onValueChange={(v) => setSource(v as MarketSource)}>
                      <SelectTrigger id="ctl-source">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        {(Object.keys(SOURCE_LABELS) as MarketSource[]).map((k) => (
                          <SelectItem key={k} value={k}>
                            {SOURCE_LABELS[k]}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </div>

                  <div className="flex flex-col gap-1.5 min-w-44">
                    <Label htmlFor="ctl-strategy">Flip Strategy</Label>
                    <Select value={strategy} onValueChange={(v) => setStrategy(v as FlipStrategy)}>
                      <SelectTrigger id="ctl-strategy">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        {(Object.keys(STRATEGY_LABELS) as FlipStrategy[]).map((k) => (
                          <SelectItem key={k} value={k}>
                            {STRATEGY_LABELS[k]}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </div>

                  <div className="flex flex-col gap-1.5 min-w-40">
                    <Label htmlFor="ctl-mode">Pricing Mode</Label>
                    <Select value={mode} onValueChange={(v) => setMode(v as PricingModeFilter)}>
                      <SelectTrigger id="ctl-mode">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        {(Object.keys(MODE_LABELS) as PricingModeFilter[]).map((k) => (
                          <SelectItem key={k} value={k}>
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

        {/* Row 2 Quick Filters (Advanced mode) */}
        {tab === 'opportunities' && advancedMode && (
          <Card gem="none">
            <CardContent className="px-5 py-3 flex flex-wrap items-center gap-x-5 gap-y-3">
              <div className="inline-flex gap-2">
                {(
                  [
                    ['ALL', 'All Types'],
                    ['spread', 'Spread'],
                    ['arb', 'Cycle Arb'],
                  ] as const
                ).map(([k, lbl]) => (
                  <Button
                    key={k}
                    type="button"
                    size="sm"
                    variant={kindFilter === k ? 'primary' : 'secondary'}
                    onClick={() => setKindFilter(k)}
                  >
                    {lbl}
                  </Button>
                ))}
              </div>

              <div className="min-w-44">
                <Select value={categoryFilter} onValueChange={setCategoryFilter}>
                  <SelectTrigger aria-label="Category filter">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="ALL">All Categories</SelectItem>
                    {availableCategories.map((cat) => (
                      <SelectItem key={cat} value={cat}>
                        {formatCategoryLabel(cat)}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>

              <div className="flex items-center gap-2">
                <Checkbox
                  id="chk-live-only"
                  checked={liveOnly}
                  onCheckedChange={(v) => setLiveOnly(v === true)}
                />
                <Label htmlFor="chk-live-only" className="inline-flex items-center gap-1.5 cursor-pointer normal-case text-xs">
                  <Radio className="h-3.5 w-3.5 text-[var(--green)]" /> Live Only
                </Label>
              </div>

              <div className="flex items-center gap-2">
                <Checkbox
                  id="chk-hide-risky"
                  checked={hideRisky}
                  onCheckedChange={(v) => setHideRisky(v === true)}
                />
                <Label htmlFor="chk-hide-risky" className="inline-flex items-center gap-1.5 cursor-pointer normal-case text-xs">
                  <ShieldAlert className="h-3.5 w-3.5 text-amber-400" /> Hide Risky / Dumps
                </Label>
              </div>
            </CardContent>
          </Card>
        )}

        {/* Pinned Active Flips Bar */}
        {tab === 'opportunities' && pinnedFlips.length > 0 && (
          <div className="obsidian-recess flex flex-wrap items-center gap-3 px-4 py-2.5 text-xs border-[var(--accent-dim)]">
            <span className="text-[var(--accent-bright)] inline-flex items-center gap-1.5 font-semibold">
              <Pin className="h-3.5 w-3.5" /> PINNED:
            </span>
            {pinnedFlips.map((pf) => (
              <div
                key={pf.id}
                className="inline-flex items-center gap-2 rounded-[6px] border border-[var(--obsidian-edge)] bg-[var(--obsidian-mid)] px-2.5 py-1"
              >
                <span className="text-[var(--text-primary)]">{pf.label}</span>
                <span className="font-mono text-[var(--text-secondary)]">({pf.buySell})</span>
                <span className="font-mono text-[var(--green)]">{pf.profitText}</span>
                <button
                  type="button"
                  title="Unpin flip"
                  onClick={() => savePins(pinnedFlips.filter((p) => p.id !== pf.id))}
                  className="text-[var(--text-muted)] hover:text-[var(--red)] cursor-pointer"
                >
                  <X className="h-3 w-3" />
                </button>
              </div>
            ))}
          </div>
        )}

        {error && (
          <div className="rounded-[8px] border border-[var(--red-border)] bg-red-950/40 px-4 py-3 text-xs text-[var(--red)]">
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
            {/* Highlights: Volume Surges & Dumping Watch */}
            {!isCompact && (
              <div className="grid grid-cols-1 md:grid-cols-2 gap-5">
                <Card gem="alt" className="min-w-0">
                  <CardHeader className="flex-row items-center justify-between space-y-0">
                    <CardTitle className="flex items-center gap-2">
                      <Flame className="h-4 w-4 text-[var(--green)] shrink-0" /> Volume Surges
                    </CardTitle>
                    <span className="text-xs text-[var(--text-muted)]">vs 24h avg</span>
                  </CardHeader>
                  <CardContent className="space-y-2">
                    {surges.length > 0 ? (
                      surges.map((s) => (
                        <button
                          key={s.label}
                          type="button"
                          onClick={() => setQuery(s.item)}
                          title={`Click to filter by ${s.item}`}
                          className="obsidian-recess flex w-full items-center justify-between gap-3 px-3 py-2 text-left cursor-pointer transition-colors hover:bg-[var(--obsidian-hover)] min-w-0"
                        >
                          <span className="truncate text-[var(--text-primary)] font-medium min-w-0">
                            {s.label}
                          </span>
                          <span className="shrink-0 inline-flex items-center gap-2 font-mono text-xs">
                            <strong className="text-[var(--green)]">{s.surge_mult}x</strong>
                            <span className="text-[var(--text-secondary)]">({s.vol_div} Div/h)</span>
                          </span>
                        </button>
                      ))
                    ) : (
                      <p className="text-xs text-[var(--text-muted)]">
                        Collecting hourly baselines for volume surges...
                      </p>
                    )}
                  </CardContent>
                </Card>

                <Card className="min-w-0">
                  <CardHeader className="flex-row items-center justify-between space-y-0">
                    <CardTitle className="flex items-center gap-2 text-[var(--red)]">
                      <TrendingDown className="h-4 w-4 text-[var(--red)] shrink-0" /> Dumping Watch (&gt;5% Drop)
                    </CardTitle>
                    <span className="text-xs text-[var(--text-muted)]">1h delta</span>
                  </CardHeader>
                  <CardContent className="space-y-2">
                    {(board?.highlights.dumping_watch ?? []).length > 0 ? (
                      board!.highlights.dumping_watch.map(([name, drop]) => (
                        <button
                          key={name}
                          type="button"
                          onClick={() => setQuery(name)}
                          className="flex w-full items-center justify-between gap-3 rounded-[6px] border border-[var(--red-border)] bg-[linear-gradient(90deg,rgba(127,29,29,0.28)_0%,var(--obsidian-recess)_100%)] px-3 py-2 text-left cursor-pointer transition-colors hover:brightness-110 min-w-0"
                        >
                          <span className="truncate text-[var(--text-primary)] font-medium min-w-0">
                            {name}
                          </span>
                          <strong className="shrink-0 font-mono text-xs text-[var(--red)]">
                            {drop}%
                          </strong>
                        </button>
                      ))
                    ) : (
                      <p className="text-xs text-[var(--text-muted)]">None dropping &gt;5%</p>
                    )}
                  </CardContent>
                </Card>
              </div>
            )}

            {/* Signal Legend (Advanced mode) */}
            {advancedMode && <SignalLegend />}

            {/* Opportunities Table (generous inner padding so nothing overlaps corner gems) */}
            <Card>
              <CardContent className="p-5 sm:px-6 sm:py-5">
                <Table>
                  <TableHeader>
                    <TableRow className="hover:bg-transparent">
                      {!advancedMode ? (
                        <>
                          <TableHead>Item Pair</TableHead>
                          <TableHead className="text-right">Buy &rarr; Sell</TableHead>
                          <TableHead className="text-right">
                            <button
                              type="button"
                              onClick={() => handleSort('profit')}
                              className={`inline-flex items-center justify-end gap-1 cursor-pointer ${
                                sortKey === 'profit' ? 'text-[var(--accent-bright)]' : ''
                              }`}
                            >
                              Est. Profit <ArrowUpDown className="h-3 w-3 opacity-75" />
                            </button>
                          </TableHead>
                          <TableHead className="text-center">Speed</TableHead>
                          <TableHead className="text-center">Safety</TableHead>
                          <TableHead className="text-right">Pin</TableHead>
                        </>
                      ) : (
                        <>
                          <TableHead className="w-10">#</TableHead>
                          <TableHead>Pair / Route</TableHead>
                          <TableHead>Data</TableHead>
                          <TableHead className="text-right">
                            <button
                              type="button"
                              onClick={() => handleSort('roi_pct')}
                              className={`inline-flex items-center gap-1 cursor-pointer ${
                                sortKey === 'roi_pct' ? 'text-[var(--accent-bright)]' : ''
                              }`}
                            >
                              ROI % <ArrowUpDown className="h-3 w-3 opacity-75" />
                            </button>
                          </TableHead>
                          <TableHead className="text-right">
                            <button
                              type="button"
                              onClick={() => handleSort('profit')}
                              className={`inline-flex items-center gap-1 cursor-pointer ${
                                sortKey === 'profit' ? 'text-[var(--accent-bright)]' : ''
                              }`}
                            >
                              {hasBudget ? `Est (${activeCurrencyMeta.short})` : 'Per Unit'}{' '}
                              <ArrowUpDown className="h-3 w-3 opacity-75" />
                            </button>
                          </TableHead>
                          <TableHead className="text-right">
                            <button
                              type="button"
                              onClick={() => handleSort('safe_cap')}
                              className={`inline-flex items-center gap-1 cursor-pointer ${
                                sortKey === 'safe_cap' ? 'text-[var(--accent-bright)]' : ''
                              }`}
                            >
                              Safe Cap <ArrowUpDown className="h-3 w-3 opacity-75" />
                            </button>
                          </TableHead>
                          {!isCompact && <TableHead>24h</TableHead>}
                          <TableHead>
                            <button
                              type="button"
                              onClick={() => handleSort('persist')}
                              className={`inline-flex items-center gap-1 cursor-pointer ${
                                sortKey === 'persist' ? 'text-[var(--accent-bright)]' : ''
                              }`}
                            >
                              Persist <ArrowUpDown className="h-3 w-3 opacity-75" />
                            </button>
                          </TableHead>
                          <TableHead className="text-right">
                            <button
                              type="button"
                              onClick={() => handleSort('winrate')}
                              className={`inline-flex items-center gap-1 cursor-pointer ${
                                sortKey === 'winrate' ? 'text-[var(--accent-bright)]' : ''
                              }`}
                            >
                              Winrate <ArrowUpDown className="h-3 w-3 opacity-75" />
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
                      <TableRow className="hover:bg-transparent">
                        <TableCell
                          colSpan={!advancedMode ? 6 : isCompact ? 10 : 11}
                          className="py-10 text-center text-[var(--text-secondary)]"
                        >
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
                        const safetyVariant =
                          safetyGrade === 'SAFE'
                            ? 'success'
                            : safetyGrade === 'RISKY'
                              ? 'destructive'
                              : 'accent';
                        const speedLabel = o.speed_label || 'MED';
                        const speedVariant =
                          speedLabel === 'FAST' ? 'info' : speedLabel === 'SLOW' ? 'secondary' : 'accent';

                        if (!advancedMode) {
                          return (
                            <TableRow
                              key={`${o.opportunity_id}-${rowNum}`}
                              onClick={() => setSelectedOppId(o.opportunity_id)}
                              className="cursor-pointer"
                            >
                              <TableCell>
                                <div className="flex items-center gap-2.5 min-w-[220px]">
                                  {o.icon_src && (
                                    <img
                                      src={o.icon_src}
                                      alt=""
                                      className="h-7 w-7 rounded-[6px] bg-[var(--obsidian-recess)] border border-[var(--obsidian-edge)] p-0.5 shrink-0 object-contain"
                                    />
                                  )}
                                  <span className="font-medium text-[var(--text-primary)] truncate">
                                    {label}
                                  </span>
                                  {o.has_live_override && <Badge variant="success">LIVE</Badge>}
                                  {claim && (
                                    <Badge variant="secondary" style={{ color: claimColor }}>
                                      {claim.claimed_by}
                                    </Badge>
                                  )}
                                </div>
                              </TableCell>
                              <TableCell className="text-right font-mono text-xs text-[var(--text-secondary)] whitespace-nowrap">
                                {formatBuySell(o)}
                              </TableCell>
                              <TableCell className="text-right font-mono text-xs whitespace-nowrap">
                                <span className="font-semibold text-[var(--accent-bright)]">
                                  {formatProfitInSelectedCurrency(o)}
                                </span>{' '}
                                <span className="text-[var(--green)]">
                                  (+{o.roi_pct.toFixed(1)}%)
                                </span>
                              </TableCell>
                              <TableCell className="text-center whitespace-nowrap">
                                <Badge variant={speedVariant}>{speedLabel}</Badge>
                              </TableCell>
                              <TableCell className="text-center whitespace-nowrap">
                                <Tooltip>
                                  <TooltipTrigger asChild>
                                    <span className="inline-flex">
                                      <Badge variant={safetyVariant}>{safetyGrade}</Badge>
                                    </span>
                                  </TooltipTrigger>
                                  {o.safety_reason && (
                                    <TooltipContent className="max-w-xs text-xs">
                                      {o.safety_reason}
                                    </TooltipContent>
                                  )}
                                </Tooltip>
                              </TableCell>
                              <TableCell
                                className="text-right"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  handleTogglePin(o);
                                }}
                              >
                                <Button
                                  type="button"
                                  size="sm"
                                  variant={isPinned ? 'primary' : 'default'}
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
                            ? 'text-[var(--green)]'
                            : o.trend_winrate_pct >= 55
                              ? 'text-amber-300'
                              : 'text-[var(--red)]';
                        return (
                          <TableRow
                            key={`${o.opportunity_id}-${rowNum}`}
                            onClick={() => setSelectedOppId(o.opportunity_id)}
                            className="cursor-pointer"
                          >
                            <TableCell className="font-mono font-semibold text-[var(--accent-bright)]">
                              {rowNum}
                            </TableCell>
                            <TableCell>
                              <div className="flex items-center gap-2.5 font-medium whitespace-nowrap">
                                {o.icon_src && (
                                  <img
                                    src={o.icon_src}
                                    alt=""
                                    className="h-7 w-7 rounded-[6px] bg-[var(--obsidian-recess)] border border-[var(--obsidian-edge)] p-0.5 shrink-0 object-contain"
                                  />
                                )}
                                <span>{label}</span>
                              </div>
                            </TableCell>
                            <TableCell>
                              {o.has_live_override ? (
                                <Badge variant="success">
                                  <CheckCircle2 className="h-3 w-3" /> LIVE
                                </Badge>
                              ) : (
                                <Badge variant="secondary">
                                  {o.kind === 'spread' ? 'Limit' : 'VWAP'}
                                </Badge>
                              )}
                            </TableCell>
                            <TableCell className="text-right font-mono font-semibold text-[var(--green)] whitespace-nowrap">
                              +{o.roi_pct.toFixed(2)}%
                            </TableCell>
                            <TableCell className="text-right font-mono font-semibold text-[var(--accent-bright)] whitespace-nowrap">
                              {formatProfitInSelectedCurrency(o)}
                            </TableCell>
                            <TableCell className="text-right font-mono text-xs whitespace-nowrap">
                              {o.max_safe_cap_div.toFixed(0)} Div/h
                            </TableCell>
                            {!isCompact && (
                              <TableCell>
                                <Sparkline values={o.sparkline} />
                              </TableCell>
                            )}
                            <TableCell className="whitespace-nowrap text-xs">
                              <span className="font-mono">{o.persistence_hits}/{o.persistence_window}</span>{' '}
                              <span className="text-[var(--text-secondary)]">({o.spread_trend})</span>
                            </TableCell>
                            <TableCell className={`text-right font-mono font-semibold ${winColor}`}>
                              {o.trend_winrate_pct.toFixed(0)}%
                            </TableCell>
                            <TableCell>
                              <div className="flex flex-wrap gap-1.5">
                                {o.signals.map((sig) => {
                                  const key = sig.toUpperCase();
                                  const meta = SIGNAL_META[key];
                                  return (
                                    <Tooltip key={sig}>
                                      <TooltipTrigger asChild>
                                        <span className="inline-flex">
                                          <Badge variant={meta?.variant ?? 'default'}>
                                            {key}
                                          </Badge>
                                        </span>
                                      </TooltipTrigger>
                                      {meta && (
                                        <TooltipContent className="max-w-xs text-xs">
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
                                        <Badge variant="accent">&lt;1u</Badge>
                                      </span>
                                    </TooltipTrigger>
                                    <TooltipContent className="max-w-xs text-xs">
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
                                size="sm"
                                variant={claim ? 'secondary' : 'default'}
                                style={claim ? { color: claimColor } : undefined}
                              >
                                {claim ? (
                                  <>
                                    <span
                                      style={{ backgroundColor: claimColor }}
                                      className="h-2 w-2 rounded-full"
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

                {/* Pagination */}
                {totalPages > 1 && (
                  <div className="flex flex-wrap items-center justify-between gap-3 border-t border-[var(--obsidian-rim)] pt-3.5 mt-3 text-xs text-[var(--text-secondary)]">
                    <span>
                      Page <strong className="font-mono text-[var(--text-primary)]">{safePage}</strong> of{' '}
                      <strong className="font-mono text-[var(--text-primary)]">{totalPages}</strong> ({filteredAndSorted.length} total)
                    </span>
                    <Pagination
                      page={safePage}
                      pageCount={totalPages}
                      onPageChange={(nextPage) => setPage(nextPage)}
                    >
                      <PaginationContent>
                        <PaginationItem>
                          <PaginationPrevious />
                        </PaginationItem>
                        {visiblePageNumbers.map((p) => (
                          <PaginationItem key={p}>
                            <PaginationLink page={p}>{p}</PaginationLink>
                          </PaginationItem>
                        ))}
                        <PaginationItem>
                          <PaginationNext />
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
        league={board?.league || league || 'Standard'}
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
