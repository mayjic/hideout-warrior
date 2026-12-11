"""Unit tests for GGG official PoE 2 Currency Exchange CDN provider."""

import pytest

from hideout_warrior.market.ggg_provider import GGGCdnProvider


def test_parse_ggg_digest_filters_league_and_computes_vwap():
    payload = {
        "next_change_id": 1734004800,
        "markets": [
            {
                "league": "Standard",
                "market_id": "divine|exalted",
                "volume_traded": {"divine": 100, "exalted": 11000},
                "lowest_ratio": {"divine": 1, "exalted": 108},
                "highest_ratio": {"divine": 1, "exalted": 112},
            },
            {
                "league": "Standard",
                "market_id": "chaos|exalted",
                "volume_traded": {"chaos": 500, "exalted": 2000},
                "lowest_ratio": {"chaos": 1, "exalted": 3.8},
                "highest_ratio": {"chaos": 1, "exalted": 4.2},
            },
            {
                "league": "Hardcore",
                "market_id": "divine|exalted",
                "volume_traded": {"divine": 50, "exalted": 4000},
                "lowest_ratio": {"divine": 1, "exalted": 80},
                "highest_ratio": {"divine": 1, "exalted": 80},
            },
        ],
    }

    snap = GGGCdnProvider.parse_digest(payload, league="Standard", hour_ts=1734001200)
    assert snap.league == "Standard"
    assert snap.timestamp == 1734001200
    assert len(snap.pairs) == 2
    assert snap.divine_to_exalt == pytest.approx(110.0)
    assert snap.chaos_to_exalt == pytest.approx(4.0)

    div_pair = next(p for p in snap.pairs if p.base_id == "divine")
    assert div_pair.quote_id == "exalted"
    assert div_pair.vwap_rate == pytest.approx(110.0)
    assert div_pair.low_rate == pytest.approx(108.0)
    assert div_pair.high_rate == pytest.approx(112.0)


def test_parse_ggg_digest_handles_empty_or_non_matching():
    snap = GGGCdnProvider.parse_digest({"markets": []}, league="Standard", hour_ts=1734001200)
    assert snap.pairs == []
    assert snap.divine_to_exalt == 100.0


def test_parse_ggg_metadata_names_and_greater_exalt_not_anchor():
    payload = {
        "markets": [
            {
                "league": "Standard",
                "market_id": "Metadata/Items/Currency/CurrencyModValues|Metadata/Items/Currency/CurrencyAddModToRare",
                "volume_traded": {
                    "Metadata/Items/Currency/CurrencyModValues": 100,
                    "Metadata/Items/Currency/CurrencyAddModToRare": 120000,
                },
                "lowest_ratio": {
                    "Metadata/Items/Currency/CurrencyModValues": 1,
                    "Metadata/Items/Currency/CurrencyAddModToRare": 1180,
                },
                "highest_ratio": {
                    "Metadata/Items/Currency/CurrencyModValues": 1,
                    "Metadata/Items/Currency/CurrencyAddModToRare": 1220,
                },
            },
            {
                "league": "Standard",
                "market_id": "Metadata/Items/Currency/CurrencyAddModToRare3|Metadata/Items/Currency/CurrencyModValues",
                "volume_traded": {
                    "Metadata/Items/Currency/CurrencyAddModToRare3": 900,
                    "Metadata/Items/Currency/CurrencyModValues": 450,
                },
                "lowest_ratio": {
                    "Metadata/Items/Currency/CurrencyAddModToRare3": 2,
                    "Metadata/Items/Currency/CurrencyModValues": 1,
                },
                "highest_ratio": {
                    "Metadata/Items/Currency/CurrencyAddModToRare3": 2,
                    "Metadata/Items/Currency/CurrencyModValues": 1,
                },
            },
        ]
    }
    snap = GGGCdnProvider.parse_digest(payload, league="Standard", hour_ts=1734001200)
    assert snap.divine_to_exalt == pytest.approx(1200.0)
    names = {(p.base_name, p.quote_name) for p in snap.pairs}
    assert ("Divine Orb", "Exalted Orb") in names
    assert ("Perfect Exalted Orb", "Divine Orb") in names


def test_fetch_digest_raw_caches_by_hour_ts(monkeypatch):
    calls = {"count": 0}

    class FakeResp:
        status_code = 200
        headers = {}

        def raise_for_status(self):
            return None

        def json(self):
            return {"markets": [{"league": "Standard", "market_id": "a|b"}]}

    def fake_get(url, headers=None, timeout=None):
        calls["count"] += 1
        return FakeResp()

    monkeypatch.setattr("hideout_warrior.market.ggg_provider.requests.get", fake_get)
    provider = GGGCdnProvider()
    first = provider.fetch_digest_raw(1734001200)
    second = provider.fetch_digest_raw(1734001200)
    assert first == second
    assert calls["count"] == 1


def test_fetch_digest_raw_retries_on_429(monkeypatch):
    calls = {"count": 0}
    sleeps = []

    class Resp429:
        status_code = 429
        headers = {"Retry-After": "1"}

        def raise_for_status(self):
            raise RuntimeError("Should not raise on first 429")

    class Resp200:
        status_code = 200
        headers = {}

        def raise_for_status(self):
            return None

        def json(self):
            return {"markets": [{"league": "Standard", "market_id": "x|y"}]}

    def fake_get(url, headers=None, timeout=None):
        calls["count"] += 1
        return Resp429() if calls["count"] == 1 else Resp200()

    monkeypatch.setattr("hideout_warrior.market.ggg_provider.requests.get", fake_get)
    monkeypatch.setattr("hideout_warrior.market.ggg_provider.time.sleep", lambda s: sleeps.append(s))
    provider = GGGCdnProvider()
    data = provider.fetch_digest_raw(1734004800)
    assert calls["count"] == 2
    assert sleeps == [1.0]
    assert "markets" in data
