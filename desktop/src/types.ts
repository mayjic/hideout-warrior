export interface ScreenRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface DesktopConfig {
  server_url: string;
  league: string;
  strategy: 'fast_undercut' | 'match_top' | 'patient_wall' | 'instant_sweep';
  budget_div: number;
  budget_currency: 'exalt' | 'chaos' | 'divine';
  fallback_quote: string;
  auto_skip_thin_walls: boolean;
  keep_ocr_running: boolean;
  scan_interval_ms: number;
  minimize_to_tray: boolean;
  push_live_enabled: boolean;
  push_token: string;
  alt_box: ScreenRect;
  want_box: ScreenRect;
  have_box: ScreenRect;
  models_dir: string;
}

export interface RuntimeStatus {
  running: boolean;
  show_boxes: boolean;
  models_ready: boolean;
  models_dir: string | null;
  models_error: string | null;
}

export interface DetectedBox {
  bbox: [number, number, number, number];
  text: string;
  confidence: number;
}

export interface TradeTier {
  left: number;
  right: number;
  stock: number;
  is_tail: boolean;
  bbox?: [number, number, number, number] | null;
}

export interface TradePlan {
  strategy: string;
  strategy_label: string;
  item_name: string;
  quote_name: string;
  reversed_orientation: boolean;
  buy_section: string;
  sell_section: string;
  buy_tier: TradeTier;
  sell_tier: TradeTier;
  skipped_thin_sell_tier?: TradeTier | null;
  skipped_thin_buy_tier?: TradeTier | null;
  recommended_buy_price: number;
  recommended_sell_price: number;
  spread_quote: number;
  roi_pct: number;
  profit_per_unit_exalt: number;
  profit_per_unit_divine: number;
  whole_units: number;
  deployed_quote: number;
  reserve_quote: number;
  gross_return_quote: number;
  budget_profit_quote: number;
  budget_profit_exalt: number;
  budget_profit_divine: number;
  step0_text?: string | null;
  step1_text: string;
  step2_text: string;
  verdict: string;
  verdict_reason: string;
  alt_hop_text?: string | null;
  alt_hop_roi_pct?: number;
}

export interface ScanReport {
  timestamp_ms: number;
  status: string;
  alt_held: boolean;
  ocr_ms: number;
  want_name: string;
  have_name: string;
  available_count: number;
  competing_count: number;
  raw_boxes: DetectedBox[];
  plan_response: {
    status: string;
    want_name: string;
    have_name: string;
    divine_to_exalt: number;
    chaos_to_exalt: number;
    plan: TradePlan | null;
    push_result?: {
      accepted: boolean;
      quarantined: boolean;
      reason?: string | null;
    } | null;
  } | null;
  error: string | null;
}

export interface OverlayPayload {
  visible: boolean;
  show_boxes: boolean;
  alt_box: ScreenRect;
  want_box: ScreenRect;
  have_box: ScreenRect;
  report: ScanReport | null;
  virtual_bounds: ScreenRect;
}

export type CalibrationTarget = 'alt_box' | 'want_box' | 'have_box';

export interface CalibrationStatePayload {
  phase: 'idle' | 'countdown' | 'snip';
  target: string;
  remaining_sec: number;
  screenshot_data_url: string | null;
  virtual_bounds: ScreenRect;
  is_black_frame?: boolean;
}

export interface BoxPreviewsPayload {
  alt_url: string | null;
  want_url: string | null;
  have_url: string | null;
  want_text: string;
  have_text: string;
  is_black: boolean;
}
