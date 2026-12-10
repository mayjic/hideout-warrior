"""Unit tests for SQLite MarketStore (snapshots, live config, watchlist)."""

from hideout_warrior.market.models import LiveOrderBook, MarketPair, MarketSnapshot
from hideout_warrior.market.store import MarketStore


def test_store_saves_and_retrieves_snapshots_and_config(tmp_path):
    store = MarketStore(tmp_path / "market.db")

    cfg = store.get_config()
    assert cfg.budget_div is None
    updated = store.update_config(budget_div=50.0, league="Dawn", min_roi_pct=5.0)
    assert updated.budget_div == 50.0
    assert updated.league == "Dawn"
    assert store.get_config().min_roi_pct == 5.0

    for idx, ts in enumerate((1700000000, 1700003600)):
        snap = MarketSnapshot(
            timestamp=ts,
            league="Dawn",
            source="hybrid",
            divine_to_exalt=110.0,
            chaos_to_exalt=4.0,
            pairs=[
                MarketPair(
                    base_id="greater-chaos",
                    quote_id="exalted",
                    base_name="Greater Chaos Orb",
                    quote_name="Exalted Orb",
                    category="currency",
                    volume_base=500.0,
                    volume_quote=3750.0 + idx * 100,
                    vwap_rate=7.5 + idx * 0.2,
                    low_rate=7.0,
                    high_rate=8.0,
                    source="hybrid",
                )
            ],
            item_prices_exalt={"greater-chaos": 7.5 + idx * 0.2},
        )
        store.save_snapshot(snap)

    snaps = store.get_recent_snapshots("Dawn", limit_hours=10)
    assert len(snaps) == 2
    assert snaps[0].timestamp < snaps[1].timestamp

    series = store.get_item_price_series("Dawn", "greater-chaos")
    assert len(series) == 2
    assert series[1] > series[0]


def test_store_watchlist_crud(tmp_path):
    store = MarketStore(tmp_path / "watch.db")
    store.add_watch(12345, "omen-of-whitening", "Omen of Whitening", min_roi_pct=4.5)
    items = store.list_watchlist(12345)
    assert len(items) == 1
    assert items[0].display_name == "Omen of Whitening"
    assert items[0].min_roi_pct == 4.5

    assert store.remove_watch(12345, "omen-of-whitening") is True
    assert store.list_watchlist(12345) == []


def test_store_live_books_claims_and_pair_history(tmp_path):
    store = MarketStore(tmp_path / "live.db")
    store.save_snapshot(
        MarketSnapshot(
            timestamp=1700000000,
            league="Standard",
            source="hybrid",
            divine_to_exalt=110.0,
            chaos_to_exalt=4.0,
            pairs=[
                MarketPair(
                    base_id="chaos",
                    quote_id="divine",
                    base_name="Chaos Orb",
                    quote_name="Divine Orb",
                    category="currency",
                    volume_base=5000.0,
                    volume_quote=900.0,
                    vwap_rate=0.18,
                    low_rate=0.16,
                    high_rate=0.20,
                    source="hybrid",
                )
            ],
            item_prices_exalt={"chaos": 20.0},
        )
    )

    hist = store.get_pair_history("Standard", "Chaos Orb", "Divine Orb")
    assert len(hist) == 1
    assert hist[0]["rate"] == 0.18

    rev_hist = store.get_pair_history("Standard", "Divine Orb", "Chaos Orb")
    assert len(rev_hist) == 1
    assert rev_hist[0]["rate"] > 5.0

    book = LiveOrderBook(
        league="Standard",
        have_id="chaos",
        want_id="divine",
        have_name="Chaos Orb",
        want_name="Divine Orb",
        tiers=[{"have_amount": 5.1, "want_amount": 1.0, "stock_available": 2091}],
        best_ratio=1.0 / 5.1,
        total_visible_stock=2091.0,
        captured_at=1700000100,
        submitted_by="Alice",
    )
    store.upsert_live_order_book(book)
    loaded = store.get_live_order_books("Standard")
    assert len(loaded) == 1
    assert loaded[0].submitted_by == "Alice"
    assert store.delete_live_order_book("Standard", "chaos", "divine") is True
    assert store.get_live_order_books("Standard") == []

    claimed = store.toggle_claim("spread:exalted>chaos>exalted", "Bob", ttl_seconds=900, now_ts=1000)
    assert claimed["claimed"] is True
    assert len(store.get_active_claims(now_ts=1500)) == 1
    assert store.get_active_claims(now_ts=2000) == []

    store.toggle_claim("spread:exalted>chaos>exalted", "Bob", ttl_seconds=900, now_ts=2100)
    unclaimed = store.toggle_claim("spread:exalted>chaos>exalted", "Bob", ttl_seconds=900, now_ts=2105)
    assert unclaimed["claimed"] is False
    assert unclaimed["claims"] == []


def test_store_user_profiles_and_color_map(tmp_path):
    store = MarketStore(tmp_path / "profiles.db")
    p1 = store.get_or_create_profile("ip:100.64.0.12", default_name="Trader-12")
    assert p1["display_name"] == "Trader-12"
    assert p1["color"].startswith("#")

    p2 = store.update_profile("ip:100.64.0.12", display_name="Agung", color="#38bdf8")
    assert p2["display_name"] == "Agung"
    assert p2["color"] == "#38bdf8"

    cmap = store.get_profile_color_map()
    assert cmap["agung"] == "#38bdf8"
