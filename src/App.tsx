import { useCallback, useEffect, useState } from 'react';
import {
  Activity,
  BarChart3,
  Crosshair,
  Globe,
  LayoutGrid,
  Layers,
  Menu,
  Monitor,
  Settings,
  Sparkles,
  X,
} from 'lucide-react';
import { Badge, Button } from '@/components/ui';
import { AiAdvisorChat } from '@/components/AiAdvisorChat';
import { ToastHost } from '@/components/ToastHost';
import { LivePathwayPage } from '@/pages/LivePathwayPage';
import { ExchangeLedgerPage } from '@/pages/ExchangeLedgerPage';
import { MarketBoardPage } from '@/pages/MarketBoardPage';
import { CalibratePage } from '@/pages/CalibratePage';
import { SettingsPage } from '@/pages/SettingsPage';
import { api, isTauri, subscribeAppEvents, type LiveScanEventPayload } from '@/lib/api';
import { DEMO_SNAPSHOT, EmptyWalletBridge } from '@/lib/demoData';
import { formatInt, formatSigned } from '@/lib/format';
import type {
  AppConfig,
  AppSnapshot,
  FlipStrategy,
  LeagueInfo,
  NavView,
  ObservedSlot,
  SecretStatus,
  ToastItem,
  TradePlan,
  WalletBridgeSnapshot,
  WalletSeedCandidate,
  WalletSummary,
} from '@/types';

const VIEW_META: Record<NavView, { title: string; subtitle: string }> = {
  'live-pathway': {
    title: 'Live Pathway',
    subtitle: 'Sticky Alt-Market-Ratio visualizer, exact PoE 2 ratios & AI Advisor',
  },
  'exchange-ledger': {
    title: 'Exchange & Ledger',
    subtitle: '10-slot Currency Exchange tracker, multi-asset wallet & double-entry journal',
  },
  'market-board': {
    title: 'Market Board',
    subtitle: 'Cross-source spread opportunities, feed telemetry & Discord board preview',
  },
  calibrate: {
    title: 'Calibrate',
    subtitle: 'H-scaled Exchange anchor, Alt-tooltip ROI, icon-hash & opt-in Beta controls',
  },
  settings: {
    title: 'Settings',
    subtitle: 'Updates, Tailscale Hub, DPAPI Discord security, AI & MCP, SQLite WAL storage',
  },
};

function formatCountdown(secs: number): string {
  const safe = Math.max(0, Math.floor(secs));
  const m = Math.floor(safe / 60);
  const s = safe % 60;
  return `${m}m ${String(s).padStart(2, '0')}s`;
}

function normalizeSlotStatus(status: unknown): ObservedSlot['status'] {
  if (typeof status !== 'string') return 'Empty';
  switch (status.toLowerCase()) {
    case 'listed':
      return 'Listed';
    case 'completed':
      return 'Completed';
    case 'cancelled':
      return 'Cancelled';
    default:
      return 'Empty';
  }
}

function normalizeSlots(raw: unknown): ObservedSlot[] {
  if (!Array.isArray(raw)) return [];
  return raw.map((item, idx) => {
    const s = (item && typeof item === 'object' ? item : {}) as Record<string, unknown>;
    return {
      slotIndex: typeof s.slotIndex === 'number' ? s.slotIndex : idx,
      status: normalizeSlotStatus(s.status),
      wantAsset: typeof s.wantAsset === 'string' ? s.wantAsset : '',
      haveAsset: typeof s.haveAsset === 'string' ? s.haveAsset : '',
      wantName: typeof s.wantName === 'string' ? s.wantName : undefined,
      haveName: typeof s.haveName === 'string' ? s.haveName : undefined,
      wantIconHash: typeof s.wantIconHash === 'string' ? s.wantIconHash : '',
      haveIconHash: typeof s.haveIconHash === 'string' ? s.haveIconHash : '',
      buyingDesaturated: Boolean(s.buyingDesaturated),
      sellingDesaturated: Boolean(s.sellingDesaturated),
      wantTotal: typeof s.wantTotal === 'number' ? s.wantTotal : 0,
      haveTotal: typeof s.haveTotal === 'number' ? s.haveTotal : 0,
      receivedQty: typeof s.receivedQty === 'number' ? s.receivedQty : 0,
      leftoverQty: typeof s.leftoverQty === 'number' ? s.leftoverQty : 0,
      rawOcr: typeof s.rawOcr === 'string' ? s.rawOcr : '',
    };
  });
}

/** One merge path for live-scan events and live-scan API responses. */
function mergeLivePayload(prev: AppSnapshot, payload: LiveScanEventPayload): AppSnapshot {
  return {
    ...prev,
    pinnedBook: payload.pinnedBook ?? null,
    pathways: payload.pathways ?? [],
    tradePlan: payload.tradePlan ?? null,
    scanHistory: payload.scanHistory ?? prev.scanHistory,
    walletBridge: payload.walletBridge ?? prev.walletBridge,
    scanMessage: payload.scanMessage ?? null,
  };
}

function scanTone(message: string): ToastItem['tone'] {
  return /not accepted|ignored|discarded|cannot|no improvement|stale/i.test(message)
    ? 'rose'
    : 'gold';
}

function normalizeWalletBridge(raw: unknown, fallback: WalletBridgeSnapshot): WalletBridgeSnapshot {
  // Snapshot payload from our own IPC/HTTP backend: shape mirrors WalletBridgeSnapshot.
  const bridge = raw as Partial<WalletBridgeSnapshot> | null;
  if (!bridge || typeof bridge !== 'object') return fallback;
  return {
    selectedAssetIds: Array.isArray(bridge.selectedAssetIds)
      ? bridge.selectedAssetIds
      : fallback.selectedAssetIds,
    armed: bridge.armed ?? null,
    rows: Array.isArray(bridge.rows) ? bridge.rows : [],
  };
}

function normalizeSnapshot(raw: unknown, fallback: AppSnapshot): AppSnapshot {
  const obj = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  const rawWallet = (obj.wallet && typeof obj.wallet === 'object'
    ? obj.wallet
    : {}) as Record<string, unknown>;
  return {
    config: {
      ...fallback.config,
      ...((obj.config && typeof obj.config === 'object' ? obj.config : {}) as Partial<AppConfig>),
    },
    secrets: {
      ...fallback.secrets,
      ...((obj.secrets && typeof obj.secrets === 'object' ? obj.secrets : {}) as Partial<SecretStatus>),
    },
    runtime: {
      ...fallback.runtime,
      ...((obj.runtime && typeof obj.runtime === 'object' ? obj.runtime : {}) as Partial<AppSnapshot['runtime']>),
    },
    storage: {
      ...fallback.storage,
      ...((obj.storage && typeof obj.storage === 'object' ? obj.storage : {}) as Partial<AppSnapshot['storage']>),
    },
    pinnedBook: (obj.pinnedBook as AppSnapshot['pinnedBook']) ?? null,
    pathways: Array.isArray(obj.pathways) ? obj.pathways : [],
    tradePlan: (obj.tradePlan as TradePlan | null | undefined) ?? null,
    walletBridge: normalizeWalletBridge(obj.walletBridge, fallback.walletBridge),
    scanMessage: typeof obj.scanMessage === 'string' ? obj.scanMessage : null,
    divineToExalt: typeof obj.divineToExalt === 'number' ? obj.divineToExalt : undefined,
    chaosToExalt: typeof obj.chaosToExalt === 'number' ? obj.chaosToExalt : undefined,
    scanHistory: Array.isArray(obj.scanHistory) ? obj.scanHistory : [],
    slots: normalizeSlots(obj.slots ?? obj.activeSlots),
    altTooltipActive: Boolean(obj.altTooltipActive),
    wallet: {
      ...fallback.wallet,
      ...(rawWallet as Partial<WalletSummary>),
      balances: Array.isArray(rawWallet.balances) ? rawWallet.balances : [],
      journal: Array.isArray(rawWallet.journal) ? rawWallet.journal : [],
    },
    opportunities: Array.isArray(obj.opportunities) ? obj.opportunities : [],
    sourceHealth: Array.isArray(obj.sourceHealth) ? obj.sourceHealth : [],
    availableLeagues: Array.isArray(obj.availableLeagues) ? obj.availableLeagues : [],
    currencyCatalog: Array.isArray(obj.currencyCatalog) ? obj.currencyCatalog : [],
    sessionActive: Boolean(obj.sessionActive),
    iconHashes: Array.isArray(obj.iconHashes) ? obj.iconHashes : [],
  };
}

export function App() {
  const [activeView, setActiveView] = useState<NavView>('live-pathway');
  const [snapshot, setSnapshot] = useState<AppSnapshot>(DEMO_SNAPSHOT);
  const [backendConnected, setBackendConnected] = useState<boolean>(false);
  const [mobileMenuOpen, setMobileMenuOpen] = useState<boolean>(false);
  const [aiDrawerOpen, setAiDrawerOpen] = useState<boolean>(false);
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const [cycleSecs, setCycleSecs] = useState<number>(
    DEMO_SNAPSHOT.runtime.nextGggCycleSecs ?? 2772
  );
  const [pendingScrollScan, setPendingScrollScan] = useState<{
    candidates: WalletSeedCandidate[];
    pagesCaptured: number;
  } | null>(null);

  const notify = useCallback(
    (message: string, tone: ToastItem['tone'] = 'gold') => {
      const id = `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
      setToasts((prev) => [...prev.slice(-3), { id, message, tone }]);
      window.setTimeout(() => {
        setToasts((prev) => prev.filter((t) => t.id !== id));
      }, 4000);
    },
    []
  );

  const dismissToast = useCallback((id: string) => {
    setToasts((prev) => prev.filter((t) => t.id !== id));
  }, []);

  const loadSnapshot = useCallback(async (silent = false) => {
    try {
      const fresh = await api.getSnapshot();
      const normalized = normalizeSnapshot(fresh, DEMO_SNAPSHOT);
      setSnapshot(normalized);
      setBackendConnected(true);
      if (normalized.runtime.nextGggCycleSecs !== undefined) {
        setCycleSecs(normalized.runtime.nextGggCycleSecs);
      }
    } catch {
      setBackendConnected(false);
      if (!silent) {
        // Keep clean fallback preview when running standalone vite dev without backend
      }
    }
  }, []);

  // Initial load + Tauri events / Browser polling
  useEffect(() => {
    void loadSnapshot(true);

    let cleanup: (() => void) | undefined;
    let pollId: number | undefined;

    if (isTauri()) {
      void subscribeAppEvents({
        onLiveScan: (payload) => {
          setSnapshot((prev) => mergeLivePayload(prev, payload));
          if (payload.scanMessage) {
            notify(payload.scanMessage, scanTone(payload.scanMessage));
          }
        },
        onSessionUpdate: (payload) => {
          setSnapshot((prev) => ({ ...prev, sessionActive: payload.sessionActive }));
        },
        onConfigUpdate: (cfg) => {
          setSnapshot((prev) => ({ ...prev, config: cfg }));
          notify('Calibration box override saved.', 'emerald');
        },
        onLedgerUpdate: (payload) => {
          setSnapshot((prev) => ({
            ...prev,
            slots: normalizeSlots(payload.slots),
            altTooltipActive: payload.altTooltipActive,
            wallet: payload.wallet,
          }));
        },
        onMarketUpdate: (payload) => {
          setSnapshot((prev) => ({
            ...prev,
            opportunities: payload.opportunities,
            sourceHealth: payload.sourceHealth,
            availableLeagues: payload.availableLeagues ?? prev.availableLeagues,
            currencyCatalog: payload.currencyCatalog ?? prev.currencyCatalog,
          }));
          void loadSnapshot(true);
        },
        onWalletScrollComplete: (payload) => {
          setPendingScrollScan({
            candidates: payload.candidates,
            pagesCaptured: payload.pagesCaptured,
          });
          setActiveView('exchange-ledger');
          notify(
            `Scroll-to-Scan merged ${payload.pagesCaptured} page(s) (${payload.candidates.length} currencies).`,
            'emerald'
          );
        },
      }).then((fn) => {
        cleanup = fn;
      });
    } else {
      pollId = window.setInterval(() => {
        void loadSnapshot(true);
      }, 10_000);
    }

    return () => {
      cleanup?.();
      if (pollId !== undefined) window.clearInterval(pollId);
    };
  }, [loadSnapshot]);

  // Desktop runtime: one snapshot refresh when a bridge proof crosses its freshness boundary, so
  // stale funded numbers are never left showing as verified.
  useEffect(() => {
    if (!isTauri()) return;
    const bridge = snapshot.walletBridge;
    const ttlMs = Math.max(1, snapshot.config.bridgeProofTtlMinutes ?? 5) * 60_000;
    const nowMs = Date.now();
    const nextBoundary = bridge.rows
      .map((row) => row.proofAtMs)
      .filter((at): at is number => typeof at === 'number')
      .map((at) => at + ttlMs)
      .filter((at) => at > nowMs)
      .sort((a, b) => a - b)[0];
    if (nextBoundary === undefined) return;
    const id = window.setTimeout(() => void loadSnapshot(true), nextBoundary - nowMs + 250);
    return () => window.clearTimeout(id);
  }, [loadSnapshot, snapshot.walletBridge, snapshot.config.bridgeProofTtlMinutes]);

  // GGG cycle countdown tick
  useEffect(() => {
    const id = window.setInterval(() => {
      setCycleSecs((s) => (s <= 1 ? 3600 : s - 1));
    }, 1000);
    return () => window.clearInterval(id);
  }, []);

  // Handlers
  const handleRescanLive = useCallback(async () => {
    try {
      const res = await api.rescanLiveRatio();
      setSnapshot((prev) => mergeLivePayload(prev, res));
      // Desktop emits the same payload as an event; only the browser needs this toast.
      if (!isTauri()) {
        notify(res.scanMessage ?? 'Live Market Ratio rescanned.', res.scanMessage ? scanTone(res.scanMessage) : 'emerald');
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Rescan failed';
      notify(msg, 'rose');
    }
  }, [notify]);

  const handlePinBook = useCallback(
    async (bookId: string) => {
      try {
        const res = await api.pinLiveBook(bookId);
        setSnapshot((prev) => mergeLivePayload(prev, res));
        setActiveView('live-pathway');
        notify('Re-pinned scan to Live Pathway.', 'gold');
      } catch {
        const local = snapshot.scanHistory.find((b) => b.id === bookId);
        if (local) {
          setSnapshot((prev) => ({ ...prev, pinnedBook: local }));
          setActiveView('live-pathway');
          notify('Re-pinned scan locally.', 'gold');
        }
      }
    },
    [notify, snapshot.scanHistory]
  );

  const handlePinMarketPair = useCallback(
    async (pairId: string) => {
      try {
        const res = await api.pinMarketPair(pairId);
        setSnapshot((prev) => mergeLivePayload(prev, res));
        setActiveView('live-pathway');
        notify('Pinned market opportunity to Live Pathway.', 'gold');
      } catch (err) {
        const pair = snapshot.opportunities.find((o) => o.id === pairId);
        if (pair) {
          setActiveView('live-pathway');
          notify(
            `Switched to Live Pathway for ${pair.baseName} → ${pair.quoteName}. Hold Alt in PoE 2 to capture live tiers.`,
            'gold'
          );
        } else {
          const msg = err instanceof Error ? err.message : 'Failed to pin pair';
          notify(msg, 'rose');
        }
      }
    },
    [notify, snapshot.opportunities]
  );

  const handleScanSlots = useCallback(async () => {
    try {
      const res = await api.scanExchangeSlots();
      setSnapshot((prev) => ({
        ...prev,
        slots: normalizeSlots(res.slots),
        altTooltipActive: res.altTooltipActive,
        wallet: res.wallet,
      }));
      notify('Currency Exchange 2×5 board scanned.', 'emerald');
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Slot scan failed';
      notify(msg, 'rose');
    }
  }, [notify]);

  const handleRefreshFeeds = useCallback(async () => {
    try {
      const res = await api.refreshMarketFeeds();
      setSnapshot((prev) => ({
        ...prev,
        opportunities: res.opportunities,
        sourceHealth: res.sourceHealth,
        currencyCatalog: res.currencyCatalog ?? prev.currencyCatalog,
      }));
      notify('Market feeds refreshed (GGG 1h & Poe2Scout).', 'emerald');
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Feed refresh failed';
      notify(msg, 'rose');
    }
  }, [notify]);

  const handleSaveConfig = useCallback(
    async (next: AppConfig): Promise<boolean> => {
      try {
        const saved = await api.saveConfig(next);
        setSnapshot((prev) => ({ ...prev, config: saved }));
        if (
          next.budgetAmount !== snapshot.config.budgetAmount ||
          next.budgetCurrency !== snapshot.config.budgetCurrency ||
          next.goldCap !== snapshot.config.goldCap
        ) {
          void loadSnapshot(true);
        }
        return true;
      } catch (err) {
        // Rejected saves (e.g. bridge proof freshness out of range) must stay visible and must
        // not be reported as saved by the caller.
        notify(err instanceof Error ? err.message : 'Config save failed', 'rose');
        return false;
      }
    },
    [loadSnapshot, notify, snapshot.config.budgetAmount, snapshot.config.budgetCurrency, snapshot.config.goldCap]
  );

  const handleChangeStrategy = useCallback(
    async (strategy: FlipStrategy) => {
      try {
        const res = await api.recomputeLivePlan(strategy);
        setSnapshot((prev) => ({
          ...prev,
          config: { ...prev.config, flipStrategy: strategy },
          tradePlan: res.tradePlan,
          pathways: res.pathways,
        }));
        void loadSnapshot(true);
      } catch {
        setSnapshot((prev) => ({
          ...prev,
          config: { ...prev.config, flipStrategy: strategy },
        }));
      }
    },
    []
  );

  const handleToggleHudSticky = useCallback(
    async (sticky: boolean) => {
      if (!(await handleSaveConfig({ ...snapshot.config, hudSticky: sticky }))) return;
      notify(
        sticky
          ? 'HUD Linger set to Sticky (persists until next Alt scan).'
          : `HUD Linger set to auto-fade after ${snapshot.config.hudLingerSecs}s.`,
        'gold'
      );
    },
    [handleSaveConfig, notify, snapshot.config]
  );

  const handleWalletUpdated = useCallback((wallet: WalletSummary) => {
    setSnapshot((prev) => ({ ...prev, wallet }));
    void loadSnapshot(true);
  }, [loadSnapshot]);

  const handleWalletBridge = useCallback(
    async (action: 'toggle' | 'arm' | 'cancel', assetId?: string) => {
      try {
        const res = await api.setWalletBridge(action, assetId);
        setSnapshot((prev) => mergeLivePayload(prev, res));
      } catch (err) {
        notify(err instanceof Error ? err.message : 'Wallet bridge action failed', 'rose');
      }
    },
    [notify]
  );

  const handleSecretsUpdated = useCallback((secrets: SecretStatus) => {
    setSnapshot((prev) => ({ ...prev, secrets }));
  }, []);

  const handleDiscordPosted = useCallback((messageId: string) => {
    setSnapshot((prev) => ({
      ...prev,
      config: { ...prev.config, discordMessageId: messageId },
    }));
  }, []);

  const handleSelectLeague = useCallback(
    async (league: string) => {
      const next = { ...snapshot.config, league };
      if (!(await handleSaveConfig(next))) return;
      notify(`Switched league to ${league}. Refreshing feeds...`, 'gold');
      await handleRefreshFeeds();
    },
    [handleRefreshFeeds, handleSaveConfig, notify, snapshot.config]
  );

  const handleToggleSession = useCallback(
    async (active: boolean) => {
      try {
        const res = await api.toggleTradingSession(active);
        setSnapshot((prev) => ({ ...prev, sessionActive: res.sessionActive }));
        notify(
          res.sessionActive
            ? 'Trading Session started — polling Currency Exchange slots every 2s.'
            : 'Trading Session paused.',
          res.sessionActive ? 'emerald' : 'zinc'
        );
      } catch (err) {
        const msg = err instanceof Error ? err.message : 'Failed to toggle session';
        notify(msg, 'rose');
      }
    },
    [notify]
  );

  const availableLeagues: LeagueInfo[] = snapshot.availableLeagues ?? [];
  const isMcpChatReady = Boolean(
    snapshot.config.mcpEnabled &&
      snapshot.config.aiBaseUrl.trim() &&
      snapshot.config.aiModel.trim()
  );

  const activeSlotsCount = snapshot.slots.filter((s) => s.status !== 'Empty').length;
  const meta = VIEW_META[activeView];

  // EXACTLY 5 GROUPED SIDEBAR MENUS — NEVER ADD EXTRA ITEMS
  const navItems: Array<{
    id: NavView;
    label: string;
    badge?: string;
    icon: typeof Activity;
  }> = [
    {
      id: 'live-pathway',
      label: 'Live Pathway',
      badge: snapshot.pinnedBook ? 'PIN' : undefined,
      icon: Activity,
    },
    {
      id: 'exchange-ledger',
      label: 'Exchange & Ledger',
      badge: `${activeSlotsCount}/10`,
      icon: LayoutGrid,
    },
    {
      id: 'market-board',
      label: 'Market Board',
      badge: String(snapshot.opportunities.length),
      icon: BarChart3,
    },
    {
      id: 'calibrate',
      label: 'Calibrate',
      badge: snapshot.config.betaEnabled ? 'BETA' : undefined,
      icon: Crosshair,
    },
    {
      id: 'settings',
      label: 'Settings',
      icon: Settings,
    },
  ];

  const sidebarContent = (
    <div className="flex h-full flex-col bg-[#0d0d10] px-3 py-4 select-none">
      {/* Brand */}
      <div className="mb-2 flex items-center justify-between border-b border-[#1e1e22] px-2 pt-1 pb-4">
        <div className="flex items-center gap-2.5">
          <div className="grid h-[30px] w-[30px] shrink-0 place-items-center rounded-[8px] border border-[#d4af37]/32 bg-gradient-to-br from-[#d4af37]/22 to-[#d4af37]/[0.04] text-[#d4af37] shadow-[inset_0_1px_0_rgba(255,255,255,0.08)]">
            <Layers className="h-4 w-4" />
          </div>
          <div>
            <div className="text-[13.5px] font-semibold tracking-[-0.015em] text-[#fafafa] leading-tight">
              Hideout Warrior
            </div>
            <div className="mt-0.5 flex items-center gap-1.5 text-[11px] text-[#71717a]">
              <span className="mono">v{snapshot.runtime.version}</span>
              <span>&middot;</span>
              <span>PoE 2</span>
            </div>
          </div>
        </div>
        <button
          type="button"
          onClick={() => setMobileMenuOpen(false)}
          className="rounded p-1 text-[#71717a] hover:text-[#fafafa] md:hidden cursor-pointer"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="px-2.5 pt-2.5 pb-1.5 text-[10.5px] font-semibold uppercase tracking-[0.06em] text-[#71717a]">
        Workspace
      </div>

      {/* Exact 5 Navigation Items */}
      <nav className="flex flex-col gap-[3px]">
        {navItems.map((item) => {
          const Icon = item.icon;
          const active = activeView === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => {
                setActiveView(item.id);
                setMobileMenuOpen(false);
              }}
              className={`flex w-full items-center justify-between gap-2.5 rounded-[8px] border px-2.5 py-[9px] text-left text-[13px] font-medium transition-all duration-150 cursor-pointer ${
                active
                  ? 'border-[#d4af37]/32 bg-gradient-to-r from-[#d4af37]/11 to-[#d4af37]/[0.03] text-[#fafafa] shadow-[inset_0_1px_0_rgba(255,255,255,0.04)]'
                  : 'border-transparent bg-transparent text-[#a1a1aa] hover:bg-[#1a1a1f] hover:text-[#fafafa]'
              }`}
            >
              <span className="flex min-w-0 items-center gap-2.5">
                <Icon
                  className={`h-4 w-4 shrink-0 ${
                    active ? 'text-[#d4af37]' : 'text-[#71717a]'
                  }`}
                />
                <span className="truncate">{item.label}</span>
              </span>
              {item.badge && (
                <span
                  className={`mono rounded-full border px-1.5 py-[1px] text-[10.5px] ${
                    active
                      ? 'border-[#d4af37]/32 bg-[#d4af37]/15 text-[#e5c354]'
                      : 'border-[#27272a] bg-[#141417] text-[#a1a1aa]'
                  }`}
                >
                  {item.badge}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      {/* Sidebar Footer Telemetry */}
      <div className="mt-auto border-t border-[#1e1e22] pt-3">
        <div className="flex flex-col gap-1.5 rounded-[9px] border border-[#27272a] bg-[#111113] p-2.5 text-[11.5px]">
          <div className="flex items-center justify-between">
            <span className="flex items-center gap-1.5 font-medium text-[#fafafa]">
              <span
                className={`h-[7px] w-[7px] rounded-full ${
                  snapshot.runtime.poe2Attached
                    ? 'bg-[#10b981] shadow-[0_0_8px_rgba(16,185,129,0.55)]'
                    : 'bg-[#f59e0b]'
                }`}
              />
              {snapshot.runtime.poe2Attached ? 'PoE 2 Attached' : 'Waiting PoE 2'}
            </span>
            <span className="mono text-[#71717a]">
              {snapshot.runtime.windowWidth}&times;{snapshot.runtime.windowHeight}
            </span>
          </div>

          <div className="flex items-center justify-between">
            <span className="text-[#71717a]">Transport</span>
            <span className="mono flex items-center gap-1 text-[#a1a1aa]">
              {isTauri() ? (
                <>
                  <Monitor className="h-3 w-3 text-[#d4af37]" /> Desktop
                </>
              ) : (
                <>
                  <Globe className="h-3 w-3 text-[#818cf8]" /> WebUI
                </>
              )}
            </span>
          </div>

          <div className="flex items-center justify-between">
            <span className="text-[#71717a]">GGG 1h Cycle</span>
            <span className="mono text-[#a1a1aa]">{formatCountdown(cycleSecs)}</span>
          </div>
        </div>
      </div>
    </div>
  );

  return (
    <div className="grid h-screen w-screen grid-cols-1 overflow-hidden bg-[#09090b] text-[#fafafa] md:grid-cols-[236px_1fr]">
      {/* Desktop Sidebar */}
      <aside className="hidden border-r border-[#27272a] md:block">
        {sidebarContent}
      </aside>

      {/* Mobile Sidebar Drawer (for Tailscale phone browsers) */}
      {mobileMenuOpen && (
        <div className="fixed inset-0 z-50 flex md:hidden">
          <div className="w-[248px] border-r border-[#27272a] shadow-2xl">
            {sidebarContent}
          </div>
          <button
            type="button"
            aria-label="Close navigation menu"
            className="flex-1 bg-black/60 backdrop-blur-xs"
            onClick={() => setMobileMenuOpen(false)}
          />
        </div>
      )}

      {/* Main Workspace */}
      <div
        className="flex h-screen flex-col overflow-hidden"
        style={{
          background:
            'radial-gradient(ellipse 60% 35% at 50% -12%, rgba(212, 175, 55, 0.05), transparent 70%), #09090b',
        }}
      >
        {/* Topbar */}
        <header className="flex h-[52px] shrink-0 items-center justify-between gap-3 border-b border-[#27272a] bg-[#09090b]/85 px-4 backdrop-blur-md md:px-6">
          <div className="flex min-w-0 items-center gap-3">
            <button
              type="button"
              onClick={() => setMobileMenuOpen(true)}
              className="rounded-md border border-[#27272a] bg-[#141417] p-1.5 text-[#a1a1aa] md:hidden cursor-pointer"
              aria-label="Open menu"
            >
              <Menu className="h-4 w-4" />
            </button>
            <h1 className="truncate text-[15px] font-semibold tracking-[-0.02em] text-[#fafafa]">
              {meta.title}
            </h1>
            <div className="hidden h-4 w-px bg-[#27272a] lg:block" />
            <span className="hidden truncate text-[12px] text-[#71717a] lg:inline">
              {meta.subtitle}
            </span>
          </div>

          <div className="flex shrink-0 items-center gap-2">
            {!backendConnected && (
              <Badge variant="amber" className="hidden sm:inline-flex">
                Preview
              </Badge>
            )}
            {isMcpChatReady && (
              <Button
                variant={aiDrawerOpen ? 'gold' : 'default'}
                size="sm"
                onClick={() => setAiDrawerOpen((v) => !v)}
              >
                <Sparkles className="h-3.5 w-3.5" />
                <span className="hidden sm:inline">AI Chat</span>
              </Button>
            )}
            <div className="hidden items-center gap-1.5 rounded-full border border-[#27272a] bg-[#111113] px-2.5 py-1 text-[11.5px] font-medium text-[#a1a1aa] sm:inline-flex">
              <span className="h-[6px] w-[6px] rounded-full bg-[#10b981] shadow-[0_0_8px_rgba(16,185,129,0.55)]" />
              <select
                value={snapshot.config.league}
                onChange={(e) => void handleSelectLeague(e.target.value)}
                aria-label="Active PoE 2 League"
                className="bg-transparent text-[#a1a1aa] outline-none cursor-pointer"
              >
                {Array.from(
                  new Set(
                    [snapshot.config.league, ...availableLeagues.map((l) => l.name)].filter(Boolean)
                  )
                ).map((name) => (
                  <option key={name} value={name} className="bg-[#111113] text-[#fafafa]">
                    {name}
                  </option>
                ))}
              </select>
            </div>
            <div className="inline-flex items-center gap-1.5 rounded-full border border-[#27272a] bg-[#111113] px-2.5 py-1 text-[11.5px] font-medium text-[#a1a1aa]">
              <span className="text-[#71717a]">Net</span>
              <span className="mono text-[#e5c354]">
                {formatInt(snapshot.wallet.totalNetWorthEx)} ex
              </span>
            </div>
            <div className="hidden items-center gap-1.5 rounded-full border border-[#27272a] bg-[#111113] px-2.5 py-1 text-[11.5px] font-medium text-[#a1a1aa] sm:inline-flex">
              <span className="text-[#71717a]">P&amp;L</span>
              <span
                className={`mono ${
                  snapshot.wallet.realizedPnlEx >= 0 ? 'text-[#34d399]' : 'text-[#fb7185]'
                }`}
              >
                {formatSigned(snapshot.wallet.realizedPnlEx, ' ex', 1)}
              </span>
            </div>
          </div>
        </header>

        {/* Scrollable Content */}
        <main className="flex-1 overflow-y-auto px-4 py-5 pb-10 md:px-6">
          <div className="mx-auto max-w-[1240px]">
            {activeView === 'live-pathway' && (
              <LivePathwayPage
                pinnedBook={snapshot.pinnedBook}
                pathways={snapshot.pathways}
                tradePlan={snapshot.tradePlan}
                scanHistory={snapshot.scanHistory}
                opportunities={snapshot.opportunities}
                wallet={snapshot.wallet}
                currencyCatalog={snapshot.currencyCatalog ?? []}
                walletBridge={snapshot.walletBridge}
                config={snapshot.config}
                mcpChatReady={isMcpChatReady}
                onRescan={handleRescanLive}
                onPinBook={handlePinBook}
                onChangeStrategy={handleChangeStrategy}
                onWalletUpdated={handleWalletUpdated}
                onToggleHudSticky={handleToggleHudSticky}
                onWalletBridge={handleWalletBridge}
                onNotify={notify}
              />
            )}

            {activeView === 'exchange-ledger' && (
              <ExchangeLedgerPage
                slots={snapshot.slots}
                altTooltipActive={snapshot.altTooltipActive}
                wallet={snapshot.wallet}
                currencyCatalog={snapshot.currencyCatalog ?? []}
                sessionActive={Boolean(snapshot.sessionActive)}
                exchangeAutoWake={snapshot.config.exchangeAutoWake}
                onToggleAutoWake={(enabled) => handleSaveConfig({ ...snapshot.config, exchangeAutoWake: enabled })}
                externalWalletScan={pendingScrollScan}
                onClearExternalWalletScan={() => setPendingScrollScan(null)}
                onScanSlots={handleScanSlots}
                onToggleSession={handleToggleSession}
                onWalletUpdated={handleWalletUpdated}
                onNotify={notify}
              />
            )}

            {activeView === 'market-board' && (
              <MarketBoardPage
                opportunities={snapshot.opportunities}
                sourceHealth={snapshot.sourceHealth}
                availableLeagues={availableLeagues}
                wallet={snapshot.wallet}
                config={snapshot.config}
                storage={snapshot.storage}
                onRefreshFeeds={handleRefreshFeeds}
                onSelectLeague={handleSelectLeague}
                onPinMarketPair={handlePinMarketPair}
                onSaveConfig={handleSaveConfig}
                onDiscordPosted={handleDiscordPosted}
                onNotify={notify}
              />
            )}

            {activeView === 'calibrate' && (
              <CalibratePage
                config={snapshot.config}
                runtime={snapshot.runtime}
                iconHashes={snapshot.iconHashes}
                onSaveConfig={handleSaveConfig}
                onNotify={notify}
              />
            )}

            {activeView === 'settings' && (
              <SettingsPage
                config={snapshot.config}
                secrets={snapshot.secrets}
                runtime={snapshot.runtime}
                storage={snapshot.storage}
                availableLeagues={availableLeagues}
                onSaveConfig={handleSaveConfig}
                onSelectLeague={handleSelectLeague}
                onSecretsUpdated={handleSecretsUpdated}
                onNotify={notify}
              />
            )}
          </div>
        </main>
      </div>

      {isMcpChatReady && aiDrawerOpen && (
        <div className="fixed inset-0 z-50 flex justify-end">
          <button
            type="button"
            aria-label="Close AI Chat"
            className="flex-1 bg-black/55 backdrop-blur-xs"
            onClick={() => setAiDrawerOpen(false)}
          />
          <div className="flex h-full w-full max-w-[480px] flex-col border-l border-[#27272a] bg-[#09090b] p-4 shadow-2xl">
            <div className="mb-3 flex items-center justify-between">
              <div className="flex items-center gap-2 text-[13.5px] font-semibold text-[#fafafa]">
                <Sparkles className="h-4 w-4 text-[#d4af37]" />
                <span>AI Advisor Chat</span>
              </div>
              <button
                type="button"
                onClick={() => setAiDrawerOpen(false)}
                className="rounded p-1 text-[#71717a] hover:text-[#fafafa] cursor-pointer"
                aria-label="Close AI Chat"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <div className="flex-1 overflow-y-auto">
              <AiAdvisorChat config={snapshot.config} onNotify={notify} compact />
            </div>
          </div>
        </div>
      )}

      <ToastHost toasts={toasts} onDismiss={dismissToast} />
    </div>
  );
}
export default App;
