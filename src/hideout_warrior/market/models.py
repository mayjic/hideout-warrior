"""Normalized market data models shared by providers, scanner, and Discord bot."""

from __future__ import annotations

from dataclasses import dataclass, field


@dataclass(frozen=True)
class MarketPair:
    """Normalized trading pair metrics from GGG CDN, poe2scout, or Hybrid."""

    base_id: str
    quote_id: str
    base_name: str
    quote_name: str
    category: str
    volume_base: float
    volume_quote: float
    vwap_rate: float
    low_rate: float
    high_rate: float
    source: str
    drift_pct: float | None = None
    lowest_stock_base: float = 0.0
    lowest_stock_quote: float = 0.0
    highest_stock_base: float = 0.0
    highest_stock_quote: float = 0.0


@dataclass
class MarketSnapshot:
    """Point-in-time or hourly market state for a PoE 2 league."""

    timestamp: int
    league: str
    source: str
    divine_to_exalt: float
    chaos_to_exalt: float
    pairs: list[MarketPair] = field(default_factory=list)
    item_prices_exalt: dict[str, float] = field(default_factory=dict)
    item_history_exalt: dict[str, list[float]] = field(default_factory=dict)
    item_icons: dict[str, str] = field(default_factory=dict)


@dataclass(frozen=True)
class LiveOrderBook:
    """Crowdsourced real-time order book tiers pushed from desktop OCR clients."""

    league: str
    have_id: str
    want_id: str
    have_name: str
    want_name: str
    tiers: list[dict]
    best_ratio: float
    total_visible_stock: float
    captured_at: int
    submitted_by: str
    quarantined: bool = False
    quarantine_reason: str | None = None


@dataclass(frozen=True)
class FlipClaim:
    """15-minute soft lock on an opportunity to avoid Tailscale team collisions."""

    opportunity_id: str
    claimed_by: str
    claimed_at: int
    expires_at: int


@dataclass(frozen=True)
class OpportunityLeg:
    """Structured single hop along a spread or multi-hop arbitrage route."""

    have_id: str
    want_id: str
    have_name: str
    want_name: str
    effective_ratio: float
    hourly_vwap_ratio: float
    hourly_volume_div: float
    source: str = "HOURLY"  # "LIVE" or "HOURLY"
    live_submitted_by: str | None = None
    live_age_seconds: int | None = None
    fillable_pct: float = 100.0


@dataclass(frozen=True)
class Opportunity:
    """A ranked spread flip or multi-hop arbitrage opportunity."""

    kind: str  # "spread" or "arb"
    pricing_mode: str  # "vwap" or "passive_limit"
    path: list[str]
    leg_summaries: list[str]
    roi_pct: float
    deployable_cap_div: float
    est_profit_div: float
    est_profit_exalt: float
    bottleneck_vol_div: float
    persistence_hits: int
    persistence_window: int
    spread_trend: str  # "Widening", "Stable", "Closing"
    trend_winrate_pct: float
    drift_warning: str | None
    source: str
    primary_item_key: str = ""
    max_safe_cap_div: float = 0.0
    profit_per_div: float = 0.0
    profit_per_div_exalt: float = 0.0
    signals: list[str] = field(default_factory=list)
    primary_icon_url: str | None = None
    quote_icon_url: str | None = None
    sparkline: list[float] = field(default_factory=list)
    two_sided: bool = True
    opportunity_id: str = ""
    steps: int = 2
    legs: list[OpportunityLeg] = field(default_factory=list)
    has_live_override: bool = False
    live_leg_count: int = 0
    fillable_pct: float = 100.0
    whole_units_valid: bool = True
    min_budget_div: float = 0.0


@dataclass
class BotConfig:
    """Live bot settings persisted in SQLite and editable via /config."""

    league: str = "Standard"
    budget_div: float | None = None
    source: str = "hybrid"
    min_roi_pct: float = 3.0
    min_persistence_hits: int = 3
    persistence_window: int = 4
    max_steps: int = 3
    volume_alpha: float = 0.10
    hop_hurdle_pct: float = 1.5
    min_hourly_vol_div: float = 10.0
    alert_channel_id: int | None = None
    last_alerted_hour_ts: int = 0
    dashboard_message_id: int | None = None
    web_dashboard_url: str | None = None
    scout_board_message_id: int | None = None
    board_rows: int = 8


@dataclass(frozen=True)
class WatchItem:
    """User-subscribed currency/item for targeted hourly pings."""

    guild_id: int
    item_key: str
    display_name: str
    min_roi_pct: float = 3.0
