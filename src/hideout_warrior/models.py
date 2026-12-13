"""Domain models for Currency Exchange order books and flip analysis."""

from __future__ import annotations

from dataclasses import dataclass, field


@dataclass(frozen=True)
class TradeTier:
    """A single price tier row in Available Trades or Competing Trades."""

    left: float
    right: float
    stock: int
    is_tail: bool = False
    bbox: tuple[int, int, int, int] | None = None

    @property
    def unit_price(self) -> float:
        """Price in I HAVE (quote) currency per 1 unit of I WANT."""
        if self.left <= 0:
            return 0.0
        return self.right / self.left

    @property
    def ratio_str(self) -> str:
        """Human-readable ratio string preserving PoE formatting."""
        left_s = f"{self.left:g}"
        right_s = f"{self.right:.2f}" if self.right % 1 else f"{int(self.right)}"
        prefix = "< " if self.is_tail else ""
        return f"{prefix}{left_s} : {right_s}"


@dataclass
class OrderBook:
    """Parsed Available and Competing tiers from the Alt Market Ratio tooltip."""

    available: list[TradeTier] = field(default_factory=list)
    competing: list[TradeTier] = field(default_factory=list)
    raw_lines: list[str] = field(default_factory=list)

    @property
    def best_ask(self) -> TradeTier | None:
        """Top non-tail Available tier (or first available if only tail exists)."""
        non_tail = [t for t in self.available if not t.is_tail]
        return non_tail[0] if non_tail else (self.available[0] if self.available else None)

    @property
    def best_bid(self) -> TradeTier | None:
        """Top non-tail Competing tier (or first competing if only tail exists)."""
        non_tail = [t for t in self.competing if not t.is_tail]
        return non_tail[0] if non_tail else (self.competing[0] if self.competing else None)

    @property
    def top_available_stock(self) -> int:
        """Stock at the top non-tail Available tier."""
        tier = self.best_ask
        return tier.stock if tier and not tier.is_tail else 0

    @property
    def top_competing_stock(self) -> int:
        """Stock at the top non-tail Competing tier."""
        tier = self.best_bid
        return tier.stock if tier and not tier.is_tail else 0

    @property
    def total_available_stock(self) -> int:
        """Total visible non-tail Available stock."""
        return sum(t.stock for t in self.available if not t.is_tail)

    @property
    def total_competing_stock(self) -> int:
        """Total visible non-tail Competing stock."""
        return sum(t.stock for t in self.competing if not t.is_tail)


@dataclass(frozen=True)
class FlipAnalysis:
    """Calculated spread, ROI, and projected profit in Exalts & Divines."""

    buy_price_quote: float
    sell_price_quote: float
    spread_quote: float
    roi_pct: float
    profit_per_unit_exalt: float
    profit_per_unit_divine: float
    budget_units: float
    budget_profit_exalt: float
    budget_profit_divine: float
    supply_stock: int
    demand_stock: int
    demand_supply_ratio: float
    divine_to_exalt_rate: float
    quote_currency: str
    want_name: str = ""
    have_name: str = ""
    quote_value_exalt: float = 1.0
    budget_profit_quote: float = 0.0


@dataclass(frozen=True)
class TradePlan:
    """Strategy-driven buy/sell execution plan for the live tooltip overlay."""

    strategy: str
    strategy_label: str
    item_name: str
    quote_name: str
    reversed_orientation: bool
    buy_section: str
    sell_section: str
    buy_tier: TradeTier
    sell_tier: TradeTier
    skipped_thin_sell_tier: TradeTier | None = None
    skipped_thin_buy_tier: TradeTier | None = None
    recommended_buy_price: float = 0.0
    recommended_sell_price: float = 0.0
    spread_quote: float = 0.0
    roi_pct: float = 0.0
    profit_per_unit_exalt: float = 0.0
    profit_per_unit_divine: float = 0.0
    whole_units: int = 0
    deployed_quote: float = 0.0
    reserve_quote: float = 0.0
    gross_return_quote: float = 0.0
    budget_profit_quote: float = 0.0
    budget_profit_exalt: float = 0.0
    budget_profit_divine: float = 0.0
    step1_text: str = ""
    step2_text: str = ""
    verdict: str = "FLIP"
    verdict_reason: str = ""
    alt_hop_text: str | None = None
    alt_hop_roi_pct: float = 0.0
    step0_text: str | None = None
    conversion_rate: float | None = None
    conversion_source: str | None = None
    conversion_avg_24h: float | None = None
