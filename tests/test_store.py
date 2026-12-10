"""Unit tests for SQLite MarketStore (snapshots, live config, watchlist)."""

from hideout_warrior.market.models import MarketPair, MarketSnapshot
from hideout_warrior.market.store import MarketStore


def test_store_saves_and_retrieves_snapshots_and_config(tmp_path):
    store = MarketStore(tmp_path / "market.db")

    cfg = store.get_config()
    assert cfg.budget_div == 20.0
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
