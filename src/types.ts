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
  autoAnchor: boolean;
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
  target?: CalibrationTarget | null;
  backgroundDataUrl?: string | null;
  screenWidth?: number;
  screenHeight?: number;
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

export interface AppSnapshot {
  config: AppConfig;
  secrets: SecretStatus;
  runtime: RuntimeInfo;
  storage: StorageInfo;
  pinnedBook: LiveOrderBook | null;
  pathways: FlipPathway[];
  scanHistory: LiveOrderBook[];
  slots: ObservedSlot[];
  altTooltipActive: boolean;
  wallet: WalletSummary;
  opportunities: MarketPair[];
  sourceHealth: SourceHealth[];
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
