import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  AdvisorChatResponse,
  AppConfig,
  AppSnapshot,
  CalibrationState,
  CalibrationTarget,
  CurrencyCatalogItem,
  ExecutionPlan,
  FlipPathway,
  LeagueInfo,
  LiveOrderBook,
  MarketPair,
  ObservedSlot,
  OverlayPayload,
  PairHistoryPoint,
  ProviderTestResult,
  RouteLegInput,
  ScreenRect,
  SecretStatus,
  SourceHealth,
  TradePlan,
  UpdateInfo,
  WalletBridgeSnapshot,
  WalletScrollScanStatus,
  WalletSeedCandidate,
  WalletSummary,
} from '@/types';

export function isTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export type SecretKeyName =
  | 'discord_token'
  | 'discord_webhook_url'
  | 'ai_api_key'
  | 'hub_access_token';

async function httpJson<T>(
  path: string,
  options?: { method?: string; body?: unknown; bearerToken?: string }
): Promise<T> {
  const headers: Record<string, string> = {
    Accept: 'application/json',
  };
  if (options?.body !== undefined) {
    headers['Content-Type'] = 'application/json';
  }
  const storedToken =
    options?.bearerToken ??
    (typeof window !== 'undefined'
      ? window.localStorage.getItem('hw_hub_token') ?? undefined
      : undefined);
  if (storedToken) {
    headers['Authorization'] = `Bearer ${storedToken}`;
  }

  const res = await fetch(path, {
    method: options?.method ?? 'GET',
    headers,
    body: options?.body !== undefined ? JSON.stringify(options.body) : undefined,
  });

  if (!res.ok) {
    let detail = `${res.status} ${res.statusText}`;
    try {
      const errJson = (await res.json()) as { error?: string; message?: string };
      detail = errJson.error ?? errJson.message ?? detail;
    } catch {
      const text = await res.text().catch(() => '');
      if (text) detail = text;
    }
    throw new Error(detail);
  }

  if (res.status === 204) {
    return undefined as T;
  }
  return (await res.json()) as T;
}

export const api = {
  // ---- Full State Snapshot ----
  async getSnapshot(): Promise<AppSnapshot> {
    if (isTauri()) {
      return invoke<AppSnapshot>('get_app_snapshot');
    }
    return httpJson<AppSnapshot>('/api/snapshot');
  },

  async checkHealth(): Promise<{ status: string; version: string }> {
    if (isTauri()) {
      return { status: 'ok', version: '1.0.0' };
    }
    return httpJson<{ status: string; version: string }>('/api/health');
  },

  // ---- Live Pathway & Scanning ----
  async rescanLiveRatio(): Promise<LiveScanEventPayload> {
    if (isTauri()) {
      return invoke<LiveScanEventPayload>('rescan_live_ratio');
    }
    return httpJson<LiveScanEventPayload>('/api/live-books/rescan', { method: 'POST' });
  },

  async pinLiveBook(bookId: string): Promise<LiveScanEventPayload> {
    if (isTauri()) {
      return invoke<LiveScanEventPayload>('pin_live_book', { bookId });
    }
    return httpJson<LiveScanEventPayload>('/api/live-books/pin', {
      method: 'POST',
      body: { bookId },
    });
  },

  async pinMarketPair(pairId: string): Promise<LiveScanEventPayload> {
    if (isTauri()) {
      return invoke<LiveScanEventPayload>('pin_market_pair', { pairId });
    }
    return httpJson<LiveScanEventPayload>('/api/market/pin', {
      method: 'POST',
      body: { pairId },
    });
  },

  async setWalletBridge(
    action: 'toggle' | 'arm' | 'cancel',
    assetId?: string
  ): Promise<LiveScanEventPayload> {
    if (isTauri()) {
      return invoke<LiveScanEventPayload>('set_wallet_bridge', {
        action,
        assetId: assetId ?? null,
      });
    }
    return httpJson<LiveScanEventPayload>('/api/live-books/bridge', {
      method: 'POST',
      body: { action, assetId: assetId ?? null },
    });
  },

  // ---- Exchange Slots & Multi-Asset Wallet ----
  async scanExchangeSlots(): Promise<{
    slots: ObservedSlot[];
    altTooltipActive: boolean;
    wallet: WalletSummary;
  }> {
    if (isTauri()) {
      return invoke<{
        slots: ObservedSlot[];
        altTooltipActive: boolean;
        wallet: WalletSummary;
      }>('scan_exchange_slots');
    }
    return httpJson<{
      slots: ObservedSlot[];
      altTooltipActive: boolean;
      wallet: WalletSummary;
    }>('/api/exchange/scan', { method: 'POST' });
  },

  async scanIHavePicker(): Promise<WalletSeedCandidate[]> {
    if (isTauri()) {
      return invoke<WalletSeedCandidate[]>('scan_i_have_picker');
    }
    return httpJson<WalletSeedCandidate[]>('/api/wallet/scan-picker', {
      method: 'POST',
    });
  },

  async startWalletScrollScan(): Promise<WalletScrollScanStatus> {
    if (!isTauri()) {
      throw new Error('Scroll-to-Scan (F7) requires the desktop app.');
    }
    return invoke<WalletScrollScanStatus>('start_wallet_scroll_scan');
  },

  async stopWalletScrollScan(): Promise<WalletScrollScanStatus> {
    if (!isTauri()) {
      throw new Error('Scroll-to-Scan (F7) requires the desktop app.');
    }
    return invoke<WalletScrollScanStatus>('stop_wallet_scroll_scan');
  },

  async getWalletScrollStatus(): Promise<WalletScrollScanStatus> {
    if (!isTauri()) {
      return {
        active: false,
        phase: 'idle',
        pagesCaptured: 0,
        pagesProcessed: 0,
        itemsFound: 0,
        message: '',
      };
    }
    return invoke<WalletScrollScanStatus>('get_wallet_scroll_status');
  },

  async seedWalletBalances(
    seeds: Array<{ assetId: string; displayName: string; freeQty: number }>
  ): Promise<WalletSummary> {
    if (isTauri()) {
      return invoke<WalletSummary>('seed_wallet_balances', { seeds });
    }
    return httpJson<WalletSummary>('/api/wallet/seed', {
      method: 'POST',
      body: { seeds },
    });
  },

  async updateWalletBalance(entry: {
    assetId: string;
    displayName: string;
    freeQty: number;
    lockedQty: number;
    avgCostEx: number;
  }): Promise<WalletSummary> {
    if (isTauri()) {
      return invoke<WalletSummary>('update_wallet_balance', entry);
    }
    return httpJson<WalletSummary>('/api/wallet/balance', {
      method: 'POST',
      body: entry,
    });
  },

  async deleteWalletBalance(assetId: string): Promise<WalletSummary> {
    if (isTauri()) {
      return invoke<WalletSummary>('delete_wallet_balance', { assetId });
    }
    throw new Error('Deleting wallet balance requires the desktop app.');
  },

  async resetLedgerAll(): Promise<WalletSummary> {
    if (isTauri()) {
      return invoke<WalletSummary>('reset_ledger_all');
    }
    throw new Error('Resetting ledger requires the desktop app.');
  },

  async toggleTradingSession(active: boolean): Promise<{ sessionActive: boolean }> {
    if (isTauri()) {
      return invoke<{ sessionActive: boolean }>('toggle_trading_session', { active });
    }
    return httpJson<{ sessionActive: boolean }>('/api/session/toggle', {
      method: 'POST',
      body: { active },
    });
  },

  // ---- Market Board & Discord ----
  async refreshMarketFeeds(): Promise<MarketEventPayload> {
    if (isTauri()) {
      return invoke<MarketEventPayload>('refresh_market_feeds');
    }
    return httpJson<MarketEventPayload>('/api/market/refresh', { method: 'POST' });
  },

  async getLeagues(): Promise<LeagueInfo[]> {
    if (isTauri()) {
      return invoke<LeagueInfo[]>('get_poe2_leagues');
    }
    return httpJson<LeagueInfo[]>('/api/market/leagues');
  },

  async postDiscordBoard(): Promise<{ messageId: string; status: string }> {
    if (isTauri()) {
      return invoke<{ messageId: string; status: string }>('post_discord_board');
    }
    return httpJson<{ messageId: string; status: string }>('/api/discord/post', {
      method: 'POST',
    });
  },

  async getDiscordBoardPreviews(): Promise<{ gggDataUrl: string; scoutDataUrl: string }> {
    if (isTauri()) {
      return invoke<{ gggDataUrl: string; scoutDataUrl: string }>('get_discord_board_previews');
    }
    return httpJson<{ gggDataUrl: string; scoutDataUrl: string }>('/api/discord/board-preview');
  },

  // ---- Calibration & Diagnostics ----
  async getCaptureDisplays(): Promise<Array<{ id: string; bounds: ScreenRect; primary: boolean }>> {
    if (!isTauri()) return [];
    return invoke('get_capture_displays');
  },
  async startCalibration(target: CalibrationTarget, delaySecs?: number): Promise<CalibrationState> {
    if (!isTauri()) {
      throw new Error('Screen calibration snip overlay requires the desktop app.');
    }
    return invoke<CalibrationState>('start_calibration', { target, delaySecs });
  },

  async completeCalibration(
    target: CalibrationTarget,
    rect: ScreenRect
  ): Promise<AppConfig> {
    if (!isTauri()) {
      throw new Error('Screen calibration requires the desktop app.');
    }
    return invoke<AppConfig>('complete_calibration', { target, rect });
  },

  async cancelCalibration(): Promise<void> {
    if (!isTauri()) return;
    await invoke<void>('cancel_calibration');
  },

  async testExchangeAnchor(): Promise<{
    ok: boolean;
    slotsDetected: number;
    anchorRect: ScreenRect;
    message: string;
  }> {
    if (!isTauri()) {
      throw new Error('Exchange anchor capture requires the desktop app.');
    }
    return invoke<{
      ok: boolean;
      slotsDetected: number;
      anchorRect: ScreenRect;
      message: string;
    }>('test_exchange_anchor');
  },

  async saveDebugSnapshot(label: string): Promise<{ path: string }> {
    if (isTauri()) {
      return invoke<{ path: string }>('save_debug_snapshot', { label });
    }
    return httpJson<{ path: string }>('/api/diagnostics/snapshot', {
      method: 'POST',
      body: { label },
    });
  },

  // ---- Config, Secrets, Updates, Storage ----
  async saveConfig(config: AppConfig): Promise<AppConfig> {
    if (isTauri()) {
      return invoke<AppConfig>('save_config', { config });
    }
    return httpJson<AppConfig>('/api/config', {
      method: 'POST',
      body: config,
    });
  },

  async saveSecret(key: SecretKeyName, value: string): Promise<SecretStatus> {
    if (isTauri()) {
      return invoke<SecretStatus>('save_secret', { key, value });
    }
    return httpJson<SecretStatus>('/api/secrets', {
      method: 'POST',
      body: { key, value },
    });
  },

  async checkForUpdates(includePrerelease: boolean): Promise<UpdateInfo> {
    if (isTauri()) {
      return invoke<UpdateInfo>('check_for_updates', { includePrerelease });
    }
    return httpJson<UpdateInfo>(
      `/api/updates/check?prerelease=${includePrerelease ? '1' : '0'}`
    );
  },

  async installUpdate(
    downloadUrl: string,
    expectedSha256?: string | null
  ): Promise<{ status: string }> {
    if (!isTauri()) {
      throw new Error('Self-update swap is only available in the Windows desktop app.');
    }
    return invoke<{ status: string }>('install_update', {
      downloadUrl,
      expectedSha256: expectedSha256 ?? null,
    });
  },

  async openLogsFolder(): Promise<void> {
    if (!isTauri()) {
      throw new Error('Opening local folder requires the desktop app.');
    }
    await invoke<void>('open_logs_folder');
  },

  async verifyDbBackup(filename: string): Promise<{ ok: boolean; message: string }> {
    if (isTauri()) {
      return invoke<{ ok: boolean; message: string }>('verify_db_backup', {
        filename,
      });
    }
    return httpJson<{ ok: boolean; message: string }>('/api/storage/verify-backup', {
      method: 'POST',
      body: { filename },
    });
  },

  // ---- AI Advisor & MCP ----
  async sendAdvisorChat(
    message: string,
    history: Array<{ role: string; content: string }>
  ): Promise<AdvisorChatResponse> {
    if (isTauri()) {
      return invoke<AdvisorChatResponse>('send_advisor_chat', {
        message,
        history,
      });
    }
    return httpJson<AdvisorChatResponse>('/api/ai/chat', {
      method: 'POST',
      body: { message, history },
    });
  },

  async fetchAiModels(): Promise<string[]> {
    if (isTauri()) {
      return invoke<string[]>('fetch_ai_models');
    }
    return httpJson<string[]>('/api/ai/models');
  },

  async testAiConnection(): Promise<ProviderTestResult> {
    if (isTauri()) {
      return invoke<ProviderTestResult>('test_ai_connection');
    }
    return httpJson<ProviderTestResult>('/api/ai/test', { method: 'POST' });
  },

  async getMcpClientConfig(): Promise<string> {
    if (isTauri()) {
      return invoke<string>('get_mcp_client_config');
    }
    const res = await httpJson<{ configJson: string }>('/api/mcp/config');
    return res.configJson;
  },

  async startOpenRouterPkce(): Promise<{ authUrl: string }> {
    if (!isTauri()) {
      throw new Error('OpenRouter PKCE callback requires the desktop app.');
    }
    return invoke<{ authUrl: string }>('start_openrouter_pkce');
  },

  // ---- Overlay Window ----
  async getOverlayState(): Promise<OverlayPayload> {
    if (!isTauri()) {
      throw new Error('Overlay state is desktop-only.');
    }
    return invoke<OverlayPayload>('get_overlay_state');
  },

  async dismissOverlay(): Promise<void> {
    if (!isTauri()) return;
    await invoke<void>('dismiss_overlay');
  },

  // ---- Whole-Integer Simulation, History & Manual Trade Log ----
  async simulateExecution(params: {
    legs: RouteLegInput[];
    budgetAmount: number;
    budgetCurrency: string;
  }): Promise<ExecutionPlan> {
    if (isTauri()) {
      return invoke<ExecutionPlan>('simulate_execution', params);
    }
    return httpJson<ExecutionPlan>('/api/market/simulate', {
      method: 'POST',
      body: params,
    });
  },

  async getPairHistory(pairId: string): Promise<PairHistoryPoint[]> {
    if (isTauri()) {
      return invoke<PairHistoryPoint[]>('get_pair_history', { pairId });
    }
    return httpJson<PairHistoryPoint[]>('/api/market/history', {
      method: 'POST',
      body: { pairId },
    });
  },

  async logManualTrade(params: {
    spentAsset: string;
    spentName: string;
    spentQty: number;
    receivedAsset: string;
    receivedName: string;
    receivedQty: number;
    note: string;
  }): Promise<WalletSummary> {
    if (isTauri()) {
      return invoke<WalletSummary>('log_manual_trade', params);
    }
    return httpJson<WalletSummary>('/api/wallet/log-trade', {
      method: 'POST',
      body: params,
    });
  },

  async recomputeLivePlan(strategy: string): Promise<{
    tradePlan: TradePlan | null;
    pathways: FlipPathway[];
  }> {
    if (isTauri()) {
      return invoke<{ tradePlan: TradePlan | null; pathways: FlipPathway[] }>(
        'recompute_live_plan',
        { strategy }
      );
    }
    return httpJson<{ tradePlan: TradePlan | null; pathways: FlipPathway[] }>(
      '/api/live-books/recompute',
      { method: 'POST', body: { strategy } }
    );
  },
};

export interface LiveScanEventPayload {
  pinnedBook: LiveOrderBook | null;
  pathways: FlipPathway[];
  tradePlan: TradePlan | null;
  scanHistory: LiveOrderBook[];
  walletBridge: WalletBridgeSnapshot;
  scanMessage?: string | null;
}

export interface LedgerEventPayload {
  slots: ObservedSlot[];
  altTooltipActive: boolean;
  wallet: WalletSummary;
}

export interface MarketEventPayload {
  opportunities: MarketPair[];
  sourceHealth: SourceHealth[];
  availableLeagues?: LeagueInfo[];
  currencyCatalog?: CurrencyCatalogItem[];
}

export interface WalletScrollCompletePayload {
  candidates: WalletSeedCandidate[];
  pagesCaptured: number;
  pagesProcessed: number;
}

export async function subscribeAppEvents(handlers: {
  onLiveScan?: (payload: LiveScanEventPayload) => void;
  onLedgerUpdate?: (payload: LedgerEventPayload) => void;
  onOverlayUpdate?: (payload: OverlayPayload) => void;
  onCalibrationState?: (payload: CalibrationState) => void;
  onMarketUpdate?: (payload: MarketEventPayload) => void;
  onSessionUpdate?: (payload: { sessionActive: boolean }) => void;
  onConfigUpdate?: (cfg: AppConfig) => void;
  onWalletScrollUpdate?: (status: WalletScrollScanStatus) => void;
  onWalletScrollComplete?: (payload: WalletScrollCompletePayload) => void;
}): Promise<() => void> {
  if (!isTauri()) {
    return () => {};
  }

  const unlisteners: UnlistenFn[] = [];
  if (handlers.onLiveScan) {
    unlisteners.push(
      await listen<LiveScanEventPayload>('live-scan-update', (ev) =>
        handlers.onLiveScan?.(ev.payload)
      )
    );
  }
  if (handlers.onLedgerUpdate) {
    unlisteners.push(
      await listen<LedgerEventPayload>('ledger-update', (ev) =>
        handlers.onLedgerUpdate?.(ev.payload)
      )
    );
  }
  if (handlers.onOverlayUpdate) {
    unlisteners.push(
      await listen<OverlayPayload>('overlay-update', (ev) =>
        handlers.onOverlayUpdate?.(ev.payload)
      )
    );
  }
  if (handlers.onCalibrationState) {
    unlisteners.push(
      await listen<CalibrationState>('calibration-state', (ev) =>
        handlers.onCalibrationState?.(ev.payload)
      )
    );
  }
  if (handlers.onMarketUpdate) {
    unlisteners.push(
      await listen<MarketEventPayload>('market-update', (ev) =>
        handlers.onMarketUpdate?.(ev.payload)
      )
    );
  }
  if (handlers.onSessionUpdate) {
    unlisteners.push(
      await listen<{ sessionActive: boolean }>('session-update', (ev) =>
        handlers.onSessionUpdate?.(ev.payload)
      )
    );
  }
  if (handlers.onConfigUpdate) {
    unlisteners.push(
      await listen<AppConfig>('config-update', (ev) =>
        handlers.onConfigUpdate?.(ev.payload)
      )
    );
  }
  if (handlers.onWalletScrollUpdate) {
    unlisteners.push(
      await listen<WalletScrollScanStatus>('wallet-scroll-update', (ev) =>
        handlers.onWalletScrollUpdate?.(ev.payload)
      )
    );
  }
  if (handlers.onWalletScrollComplete) {
    unlisteners.push(
      await listen<WalletScrollCompletePayload>('wallet-scroll-complete', (ev) =>
        handlers.onWalletScrollComplete?.(ev.payload)
      )
    );
  }

  return () => {
    for (const unlisten of unlisteners) {
      unlisten();
    }
  };
}
