"""Unit tests for HybridProvider multi-source merge and fallback."""

from unittest.mock import MagicMock

import pytest
import requests

from hideout_warrior.market.hybrid_provider import HybridProvider
from hideout_warrior.market.models import MarketPair, MarketSnapshot


def test_hybrid_merges_names_history_and_flags_drift():
    ggg_snap = MarketSnapshot(
        timestamp=1734001200,
        league="Standard",
        source="ggg",
        divine_to_exalt=110.0,
        chaos_to_exalt=4.0,
        pairs=[
            MarketPair(
                base_id="omen-of-amelioration",
                quote_id="exalted",
                base_name="Omen Of Amelioration",
                quote_name="Exalted Orb",
                category="currency",
                volume_base=200.0,
                volume_quote=20000.0,
                vwap_rate=100.0,
                low_rate=95.0,
                high_rate=105.0,
                source="ggg",
            )
        ],
        item_prices_exalt={"omen-of-amelioration": 100.0},
    )
    scout_snap = MarketSnapshot(
        timestamp=1734002000,
        league="Standard",
        source="poe2scout",
        divine_to_exalt=110.0,
        chaos_to_exalt=4.0,
        pairs=[
            MarketPair(
                base_id="omen-of-amelioration",
                quote_id="exalted",
                base_name="Omen of Amelioration",
                quote_name="Exalted Orb",
                category="omens",
                volume_base=200.0,
                volume_quote=21200.0,
                vwap_rate=106.0,
                low_rate=98.0,
                high_rate=106.0,
                source="poe2scout",
            )
        ],
        item_prices_exalt={"omen-of-amelioration": 106.0},
        item_history_exalt={"omen-of-amelioration": [98.0, 100.0, 103.0, 106.0]},
    )

    ggg_mock = MagicMock()
    ggg_mock.fetch_latest_snapshot.return_value = ggg_snap
    scout_mock = MagicMock()
    scout_mock.fetch_snapshot.return_value = scout_snap

    provider = HybridProvider(ggg_provider=ggg_mock, scout_provider=scout_mock)
    merged = provider.get_snapshot("hybrid", "Standard")

    assert merged.source == "hybrid"
    assert len(merged.pairs) == 1
    assert merged.pairs[0].drift_pct == pytest.approx(6.0)
    assert "omen-of-amelioration" in merged.item_history_exalt


def test_hybrid_falls_back_to_scout_when_ggg_fails():
    scout_snap = MarketSnapshot(
        timestamp=1734002000,
        league="Standard",
        source="poe2scout",
        divine_to_exalt=110.0,
        chaos_to_exalt=4.0,
        pairs=[
            MarketPair(
                base_id="chaos",
                quote_id="exalted",
                base_name="Chaos Orb",
                quote_name="Exalted Orb",
                category="currency",
                volume_base=1000.0,
                volume_quote=4000.0,
                vwap_rate=4.0,
                low_rate=3.8,
                high_rate=4.2,
                source="poe2scout",
            )
        ],
    )
    ggg_mock = MagicMock()
    ggg_mock.fetch_latest_snapshot.side_effect = requests.RequestException("timeout")
    scout_mock = MagicMock()
    scout_mock.fetch_snapshot.return_value = scout_snap

    provider = HybridProvider(ggg_provider=ggg_mock, scout_provider=scout_mock)
    snap = provider.get_snapshot("hybrid", "Standard")
    assert snap.source == "poe2scout"
    assert len(snap.pairs) == 1


def test_hybrid_drift_is_divine_normalized_across_different_div_ex_rates():
    # Both GGG and poe2scout value Omen at exactly 0.1 Div despite different Div/Ex anchors
    ggg_snap = MarketSnapshot(
        timestamp=1734001200,
        league="Standard",
        source="ggg",
        divine_to_exalt=2000.0,
        chaos_to_exalt=200.0,
        pairs=[
            MarketPair(
                base_id="omen",
                quote_id="divine",
                base_name="Omen",
                quote_name="Divine Orb",
                category="omens",
                volume_base=100.0,
                volume_quote=10.0,
                vwap_rate=0.1,
                low_rate=0.1,
                high_rate=0.1,
                source="ggg",
            )
        ],
        item_prices_exalt={"omen": 200.0},
    )
    scout_snap = MarketSnapshot(
        timestamp=1734002000,
        league="Standard",
        source="poe2scout",
        divine_to_exalt=1200.0,
        chaos_to_exalt=120.0,
        pairs=[],
        item_prices_exalt={"omen": 120.0},
    )
    merged = HybridProvider.merge_snapshots(ggg_snap, scout_snap)
    assert merged.pairs[0].drift_pct == pytest.approx(0.0, abs=0.01)
