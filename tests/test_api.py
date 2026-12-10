"""Unit tests for poe2scout API client."""

from unittest.mock import MagicMock, patch

from hideout_warrior.api import Poe2ScoutClient


def test_poe2scout_parses_leagues_and_caches():
    payload = [
        {"value": "Standard", "divinePrice": 112.5},
        {"value": "Hardcore", "divinePrice": 85.0},
    ]
    mock_resp = MagicMock()
    mock_resp.json.return_value = payload
    mock_resp.raise_for_status.return_value = None

    client = Poe2ScoutClient(cache_ttl_seconds=300.0)
    with patch("hideout_warrior.api.requests.get", return_value=mock_resp) as mock_get:
        rate, src = client.get_divine_rate("Standard")
        assert rate == 112.5
        assert "poe2scout" in src
        assert mock_get.call_count == 1

        # Second call should use cache
        rate2, _ = client.get_divine_rate("Hardcore")
        assert rate2 == 85.0
        assert mock_get.call_count == 1


def test_manual_override_skips_network():
    client = Poe2ScoutClient()
    with patch("hideout_warrior.api.requests.get") as mock_get:
        rate, src = client.get_divine_rate("Standard", manual_override=150.0)
        assert rate == 150.0
        assert src == "Manual"
        mock_get.assert_not_called()


def test_chaos_rate_and_currency_resolution():
    leagues_payload = [
        {"value": "Standard", "divinePrice": 120.0, "chaosDivinePrice": 30.0},
    ]
    currencies_payload = {
        "items": [
            {"text": "Greater Chaos Orb", "currentPrice": 7.5},
        ]
    }

    def _fake_get(url, **kwargs):
        resp = MagicMock()
        resp.raise_for_status.return_value = None
        if "leagues" in url.lower():
            resp.json.return_value = leagues_payload
        else:
            resp.json.return_value = currencies_payload
        return resp

    client = Poe2ScoutClient(cache_ttl_seconds=300.0)
    with patch("hideout_warrior.api.requests.get", side_effect=_fake_get):
        chaos_ex, _ = client.get_chaos_rate("Standard")
        assert chaos_ex == 4.0

        val_ex, div_ex, name = client.resolve_currency_exalt_value("Chaos Orb", "Standard")
        assert val_ex == 4.0
        assert div_ex == 120.0
        assert name == "Chaos Orb"

        g_val, _, _ = client.resolve_currency_exalt_value("Greater Chaos Orb", "Standard")
        assert g_val == 7.5


def test_poe2scout_pascal_case_leagues_and_snapshot_pairs():
    leagues_payload = [
        {"Value": "Standard", "DivinePrice": 1200.0, "ChaosDivinePrice": 6.0},
    ]
    pairs_payload = [
        {
            "CurrencyOne": {"Text": "Divine Orb"},
            "CurrencyTwo": {"Text": "Vaal Orb"},
            "CurrencyOneData": {"RelativePrice": 1200.0},
            "CurrencyTwoData": {"RelativePrice": 12.0},
        }
    ]

    def _fake_get(url, **kwargs):
        resp = MagicMock()
        resp.raise_for_status.return_value = None
        if "leagues" in url.lower() and "snapshotpairs" not in url.lower():
            resp.json.return_value = leagues_payload
        else:
            resp.json.return_value = pairs_payload
        return resp

    client = Poe2ScoutClient(cache_ttl_seconds=300.0)
    with patch("hideout_warrior.api.requests.get", side_effect=_fake_get):
        div_rate, _ = client.get_divine_rate("Standard")
        assert div_rate == 1200.0
        chaos_rate, _ = client.get_chaos_rate("Standard")
        assert chaos_rate == 200.0
        val, _, _ = client.resolve_currency_exalt_value("Vaal Orb", "Standard")
        assert val == 12.0
