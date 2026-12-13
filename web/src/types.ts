export type MarketSource = 'hybrid' | 'ggg' | 'poe2scout';
export type FlipStrategy = 'fast_undercut' | 'match_top' | 'patient_wall' | 'instant_sweep';
export type PricingModeFilter = 'both' | 'spread' | 'vwap';
export type BudgetCurrency = 'exalt' | 'chaos' | 'divine';
export type SafetyGrade = 'SAFE' | 'CAUTION' | 'RISKY';
export type SpeedLabel = 'FAST' | 'MED' | 'SLOW';

export interface CurrencyOption {
  id: string;
  name: string;
  category: string;
  icon_src?: string | null;
}

export interface OpportunityLeg {
  have_id: string;
  want_id: string;
  have_name: string;
  want_name: string;
  effective_ratio: number;
  hourly_vwap_ratio: number;
  hourly_volume_div: number;
  source: 'LIVE' | 'HOURLY';
  live_submitted_by: string | null;
  live_age_seconds: number | null;
  fillable_pct: number;
}

export interface Opportunity {
  opportunity_id: string;
  kind: 'spread' | 'arb';
  pricing_mode: 'vwap' | 'passive_limit';
  path: string[];
  leg_summaries: string[];
  steps: number;
  legs: OpportunityLeg[];
  roi_pct: number;
  deployable_cap_div: number;
  est_profit_div: number;
  est_profit_exalt: number;
  bottleneck_vol_div: number;
  persistence_hits: number;
  persistence_window: number;
  spread_trend: string;
  trend_winrate_pct: number;
  drift_warning: string | null;
  source: string;
  category?: string;
  primary_item_key: string;
  max_safe_cap_div: number;
  profit_per_div: number;
  profit_per_div_exalt: number;
  signals: string[];
  icon_src?: string | null;
  primary_icon_url?: string | null;
  quote_icon_url?: string | null;
  sparkline: number[];
  two_sided: boolean;
  has_live_override: boolean;
  live_leg_count: number;
  fillable_pct: number;
  whole_units_valid: boolean;
  min_budget_div: number;
  safety_grade?: SafetyGrade;
  safety_reason?: string;
  speed_label?: SpeedLabel;
  est_profit_chaos?: number;
}

export interface LiveOrderBook {
  league: string;
  have_id: string;
  want_id: string;
  have_name: string;
  want_name: string;
  tiers: Array<{ have_amount: number; want_amount: number; stock_available: number }>;
  best_ratio: number;
  total_visible_stock: number;
  captured_at: number;
  submitted_by: string;
  quarantined: boolean;
  quarantine_reason: string | null;
  ttl_seconds: number;
  age_seconds: number;
  remaining_seconds: number;
  is_fresh: boolean;
}

export interface StaleWantedLeg {
  have_id: string;
  want_id: string;
  have_name: string;
  want_name: string;
  best_opp_roi_pct: number;
  best_opp_profit_div: number;
  hourly_volume_div: number;
  count: number;
}

export interface FlipClaim {
  opportunity_id: string;
  claimed_by: string;
  claimed_by_color?: string;
  claimed_at: number;
  expires_at: number;
}

export interface VolumeSurgeEntry {
  label: string;
  item: string;
  surge_mult: number;
  vol_div: number;
}

export interface BoardHighlights {
  divine_to_exalt: number;
  chaos_to_exalt: number;
  divine_to_exalt_24h_avg?: number | null;
  chaos_to_exalt_24h_avg?: number | null;
  divine_icon_src?: string | null;
  chaos_icon_src?: string | null;
  exalt_icon_src?: string | null;
  div_ex_series?: number[];
  div_ex_change_pct?: number | null;
  hottest_liquidity: Array<[string, number]>;
  volume_surges?: VolumeSurgeEntry[];
  dumping_watch: Array<[string, number]>;
}

export interface BoardResponse {
  league: string;
  source: MarketSource;
  strategy: FlipStrategy;
  budget_div: number | null;
  budget_currency?: BudgetCurrency;
  budget_amount?: number | null;
  budget_check: boolean;
  skip_thin_walls?: boolean;
  updated_utc: string;
  highlights: BoardHighlights;
  opportunities: Opportunity[];
  currency_options?: CurrencyOption[];
  live_books: LiveOrderBook[];
  stale_wanted_legs: StaleWantedLeg[];
  claims: FlipClaim[];
  available_sources: MarketSource[];
}

export interface UserIdentity {
  name: string;
  login: string | null;
  ip?: string | null;
  color?: string;
  source: 'tailscale' | 'ip_profile' | 'fallback';
}

export interface HistoryPoint {
  time: number;
  rate: number;
  low: number;
  high: number;
  volume_div: number;
}

export interface ExecutionStep {
  step: number;
  kind: 'convert' | 'trade';
  have_name: string;
  want_name: string;
  have_qty: number;
  want_qty: number;
  rate: number;
  source: string;
  note: string;
}

export interface ExecutionPlan {
  steps: ExecutionStep[];
  executable: boolean;
  warning: string | null;
  start_currency: string;
  start_budget_int: number;
  deployed_quote_int: number;
  gross_return_quote_int: number;
  net_profit_quote_int: number;
  net_roi_pct: number;
  whole_units: number;
}
