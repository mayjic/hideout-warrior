export interface ScreenRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface TierPayload {
  left: number;
  right: number;
  stock: number;
  is_tail?: boolean;
  isTail?: boolean;
  bbox?: [number, number, number, number] | null;
}

export interface LiveOrderBook {
  id: string;
  timestampMs: number;
  wantAsset: string;
  haveAsset: string;
  wantName?: string;
  haveName?: string;
  wantIconUrl?: string | null;
  haveIconUrl?: string | null;
  wantIconHash?: string;
  haveIconHash?: string;
  marketRatio: number;
  available: TierPayload[];
  competing: TierPayload[];
  isLive: boolean;
}

export type PriceSource = 'LIVE' | 'GGG_1H' | 'SCOUT';

export interface PathwayLeg {
  fromAsset: string;
  toAsset: string;
  source: PriceSource | string;
  wantQty: number;
  haveQty: number;
  rate: number;
  goldCost: number;
  queueDepth: number;
  baitWallWarning: boolean;
}

export interface FlipPathway {
  id: string;
  mode: 'TAKER' | 'MAKER' | string;
  legs: PathwayLeg[];
  inputAsset: string;
  inputQty: number;
  outputQty: number;
  profitQty: number;
  roiPct: number;
  totalGold: number;
  profitPer10kGold: number;
  driftWarning?: string | null;
  warnings: string[];
}

export type SlotStatus = 'Empty' | 'Listed' | 'Completed' | 'Cancelled';

export interface ObservedSlot {
  slotIndex: number;
  status: SlotStatus;
  wantAsset: string;
  haveAsset: string;
  wantName?: string;
  haveName?: string;
  wantIconHash: string;
  haveIconHash: string;
  buyingDesaturated: boolean;
  sellingDesaturated: boolean;
  wantTotal: number;
  haveTotal: number;
  receivedQty: number;
  leftoverQty: number;
  rawOcr: string;
}

export interface WalletSeedCandidate {
  assetId: string;
  displayName: string;
  detectedQty: number;
  confidence: number;
  iconHash?: string;
}

export interface AssetBalance {
  assetId: string;
  displayName: string;
  iconHash?: string;
  freeQty: number;
  lockedQty: number;
  avgCostEx: number;
  totalCostEx: number;
  markPriceEx?: number;
  realizedPnlEx?: number;
}

export interface JournalEntry {
  id: string;
  timestampMs: number;
  kind: string;
  spentAsset: string;
  spentQty: number;
  receivedAsset: string;
  receivedQty: number;
  goldFee?: number;
  realizedPnlEx?: number;
  note: string;
}

export interface WalletSummary {
  balances: AssetBalance[];
  journal: JournalEntry[];
  totalNetWorthEx: number;
  totalNetWorthDiv: number;
  realizedPnlEx: number;
}

export interface SourceHealth {
  name: string;
  status: 'LIVE' | 'CACHED' | 'OFFLINE' | string;
  lastUpdatedMs: number;
  pairCount: number;
  latencyMs?: number;
  error?: string | null;
}

export type FlipStrategy = 'fast_undercut' | 'match_top' | 'patient_wall' | 'instant_sweep';

export interface ExecutionStep {
  step: number;
  kind: 'convert' | 'trade' | string;
  haveName: string;
  wantName: string;
  haveQty: number;
  wantQty: number;
  rate: number;
  source: string;
  note: string;
}

export interface ExecutionPlan {
  totalGold: number;
  steps: ExecutionStep[];
  executable: boolean;
  warning?: string | null;
  startCurrency: string;
  startBudgetInt: number;
  deployedQuoteInt: number;
  grossReturnQuoteInt: number;
  netProfitQuoteInt: number;
  netRoiPct: number;
  wholeUnits: number;
  budgetUtilizationPct: number;
  leftoverQuoteInt: number;
}

export interface RouteLegInput {
  haveAsset: string;
  wantAsset: string;
  haveName: string;
  wantName: string;
  effectiveRatio: number;
  source: string;
  fillablePct?: number;
}

export interface TradePlan {
  totalGold: number;
  strategy: FlipStrategy | string;
  strategyLabel: string;
  itemName: string;
  quoteName: string;
  reversedOrientation: boolean;
  buySection: string;
  sellSection: string;
  recommendedBuyPrice: number;
  recommendedSellPrice: number;
  spreadQuote: number;
  roiPct: number;
  wholeUnits: number;
  deployedQuote: number;
  reserveQuote: number;
  grossReturnQuote: number;
  budgetProfitQuote: number;
  budgetProfitExalt: number;
  budgetProfitDivine: number;
  step0Text?: string | null;
  step1Text: string;
  step2Text: string;
  verdict: 'FLIP' | 'TIGHT' | 'NO_BUDGET' | 'AVOID' | string;
  verdictReason: string;
  skippedThinSell: boolean;
  minBuyQuote: number;
  minUnits: number;
  minSellQuote: number;
}

export interface PairHistoryPoint {
  pairId: string;
  vwapRate: number;
  lowRate: number;
  highRate: number;
  hourlyVolumeDiv: number;
  spreadPct: number;
  capturedAt: number;
}

export interface MarketPair {
  id: string;
  baseAsset: string;
  quoteAsset: string;
  baseName: string;
  quoteName: string;
  baseIconUrl?: string | null;
  quoteIconUrl?: string | null;
  vwapRate: number;
  lowRate: number;
  highRate: number;
  hourlyVolumeDiv: number;
  spreadPct: number;
  source: string;
  persistenceHits: number;
  persistenceWindow: number;
  winratePct: number;
  profitPer10kGold?: number;
  safeCapDiv?: number;
  baitWall?: boolean;
  signals: string[];
  kind?: 'spread' | 'multihop' | string;
  path?: string[];
  legs?: RouteLegInput[];
  slope24hPct?: number;
  volRatio?: number;
  priceHistory?: number[];
  estFillTimeMin?: number;
  capitalTurnoverPct?: number;
  riskScore?: number;
  isHighRisk?: boolean;
  riskFlags?: string[];
  isStagnant?: boolean;
  executionPlan?: ExecutionPlan | null;
}

export type ServerMode = 'standalone' | 'remote_hub';
export type DiscordMode = 'off' | 'webhook' | 'bot';
export type AiProtocol = 'openai' | 'anthropic' | 'gemini';
export type AiToolMode = 'auto' | 'snapshot';
export type CalibrationTarget = 'exchangeBox' | 'altBox' | 'wantBox' | 'haveBox';

export interface AppConfig {
  league: string;
  serverMode: ServerMode;
  hubUrl: string;
  hubPort: number;
  bindTailscale: boolean;
  allowBrowserAiChat: boolean;
  hudLingerSecs: number;
  hudSticky?: boolean;
  calibrationDelaySecs?: number;
  captureDisplayId?: string;
  flipStrategy?: FlipStrategy | string;
  budgetAmount?: number;
  budgetCurrency?: string;
  goldCap?: number | null;
  maxHops?: number;
  bridgeProofTtlMinutes?: number;
  autoAnchor: boolean;
  exchangeAutoWake: boolean;
  betaEnabled: boolean;
  prereleaseChannel: boolean;
  discordMode: DiscordMode;
  discordChannelId: string;
  discordMessageId: string;
  discordIntervalMins: number;
  discordQuietStartHour: number;
  discordQuietEndHour: number;
  discordQuietEnabled?: boolean;
  aiProtocol: AiProtocol;
  aiBaseUrl: string;
  aiModel: string;
  aiToolMode: AiToolMode;
  mcpEnabled: boolean;
  exchangeBox?: ScreenRect | null;
  altBox?: ScreenRect | null;
  wantBox?: ScreenRect | null;
  haveBox?: ScreenRect | null;
}

export interface SecretStatus {
  hasDiscordToken: boolean;
  hasDiscordWebhook: boolean;
  hasAiApiKey: boolean;
  mcpBearerTokenPreview: string;
  hubAccessTokenPreview?: string;
}

export interface UpdateInfo {
  currentVersion: string;
  latestVersion: string;
  updateAvailable: boolean;
  isPrerelease: boolean;
  releaseUrl: string;
  downloadUrl?: string | null;
  expectedSha256?: string | null;
  releaseNotes?: string | null;
}

export interface BackupEntry {
  filename: string;
  sizeBytes: number;
  createdMs: number;
}

export interface StorageInfo {
  isPortable: boolean;
  dataDir: string;
  logsDir: string;
  dbPath: string;
  schemaVersion: number;
  journalMode: string;
  dbSizeBytes: number;
  backups: BackupEntry[];
}

export interface RuntimeInfo {
  version: string;
  singleInstanceActive: boolean;
  pid: number;
  poe2Attached: boolean;
  windowWidth: number;
  windowHeight: number;
  dpiScale: number;
  goldReserve?: number;
  nextGggCycleSecs?: number;
}

export interface CalibrationState {
  active: boolean;
  phase?: 'idle' | 'countdown' | 'snip' | string;
  remainingSec?: number;
  target?: CalibrationTarget | null;
  backgroundDataUrl?: string | null;
  originX?: number;
  originY?: number;
  screenWidth?: number;
  screenHeight?: number;
  isBlackFrame?: boolean;
}

export interface WalletScrollScanStatus {
  active: boolean;
  phase: 'idle' | 'capturing' | 'merging' | 'done' | 'error' | string;
  pagesCaptured: number;
  pagesProcessed: number;
  itemsFound: number;
  message: string;
}

export interface OverlayPayload {
  visible: boolean;
  altHeld: boolean;
  altPaused: boolean;
  sessionAwake: boolean;
  lingerSecs: number;
  sticky: boolean;
  pinnedBook?: LiveOrderBook | null;
  pathways: FlipPathway[];
  tradePlan?: TradePlan | null;
  walletScroll?: WalletScrollScanStatus | null;
}

export interface IconHashEntry {
  assetId: string;
  displayName: string;
  phashHex: string;
  iconUrl?: string | null;
}

export interface AdvisorMessage {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  timestampMs: number;
  modeUsed?: string;
  modelUsed?: string;
}

export interface AdvisorChatResponse {
  reply: string;
  modeUsed: string;
  modelUsed: string;
  toolCallsCount?: number;
}

export interface ProviderTestResult {
  ok: boolean;
  latencyMs: number;
  message: string;
}

export interface DiscordBoardPreview {
  title: string;
  league: string;
  updatedMs: number;
  messageId: string;
  channelId: string;
  rows: Array<{
    pair: string;
    spreadPct: number;
    source: string;
    volumeDiv: number;
    winratePct: number;
  }>;
  footer: string;
}

export interface CurrencyCatalogItem {
  assetId: string;
  displayName: string;
  iconUrl?: string | null;
  priceEx: number;
}

export interface WalletBridgeArm {
  fromAsset: string;
  toAsset: string;
}

export interface WalletBridgeRow {
  fromAsset: string;
  fromName: string;
  toAsset: string;
  toName: string;
  source: 'GGG_1H' | 'SCOUT' | 'LIVE' | null;
  proofAtMs: number | null;
  budgetAdded: number;
  baselineProfit: number;
  fundedProfit: number;
  incrementalProfit: number;
  bridgeGold: number;
  message: string | null;
}

export interface WalletBridgeSnapshot {
  selectedAssetIds: string[];
  armed: WalletBridgeArm | null;
  rows: WalletBridgeRow[];
}

export interface LeagueInfo {
  name: string;
  shortName: string;
  isCurrent: boolean;
  divinePrice: number;
}

export interface AppSnapshot {
  config: AppConfig;
  secrets: SecretStatus;
  runtime: RuntimeInfo;
  storage: StorageInfo;
  pinnedBook: LiveOrderBook | null;
  pathways: FlipPathway[];
  tradePlan?: TradePlan | null;
  walletBridge: WalletBridgeSnapshot;
  divineToExalt?: number;
  chaosToExalt?: number;
  scanHistory: LiveOrderBook[];
  scanMessage?: string | null;
  slots: ObservedSlot[];
  altTooltipActive: boolean;
  wallet: WalletSummary;
  opportunities: MarketPair[];
  sourceHealth: SourceHealth[];
  availableLeagues?: LeagueInfo[];
  currencyCatalog?: CurrencyCatalogItem[];
  sessionActive?: boolean;
  iconHashes: IconHashEntry[];
}

export type NavView =
  | 'live-pathway'
  | 'exchange-ledger'
  | 'market-board'
  | 'calibrate'
  | 'settings';

export interface ToastItem {
  id: string;
  message: string;
  tone?: 'gold' | 'emerald' | 'rose' | 'zinc';
}
