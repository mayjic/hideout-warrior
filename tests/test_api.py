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
