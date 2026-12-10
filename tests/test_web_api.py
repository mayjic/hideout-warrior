"""Unit tests for the embedded Tailscale FastAPI Web GUI."""

from fastapi.testclient import TestClient

from hideout_warrior.bot.icons import IconManager
from hideout_warrior.market.models import MarketPair, MarketSnapshot
from hideout_warrior.market.scanner import MarketScanner
from hideout_warrior.market.store import MarketStore
from hideout_warrior.web.server import create_web_app


def test_web_gui_index_and_api_board(tmp_path):
    store = MarketStore(tmp_path / "web.db")
    snap = MarketSnapshot(
        timestamp=1734001200,
        league="Standard",
        source="hybrid",
        divine_to_exalt=1200.0,
        chaos_to_exalt=200.0,
        pairs=[
            MarketPair(
                base_id="greater-chaos-orb",
                quote_id="exalted",
                base_name="Greater Chaos Orb",
                quote_name="Exalted Orb",
                category="currency",
                volume_base=1000.0,
                volume_quote=75000.0,
                vwap_rate=75.0,
                low_rate=70.0,
                high_rate=80.0,
                source="hybrid",
            )
        ],
        item_prices_exalt={"greater-chaos-orb": 75.0},
    )
    store.save_snapshot(snap)
    icons = IconManager(tmp_path / "icons")
    app = create_web_app(
        store=store,
        provider=None,
        scanner=MarketScanner(),
        icon_manager=icons,
    )
    client = TestClient(app)

    html_resp = client.get("/")
    assert html_resp.status_code == 200
    assert "HIDEOUT WARRIOR" in html_resp.text

    board_resp = client.get("/api/board?budget=25")
    assert board_resp.status_code == 200
    data = board_resp.json()
    assert data["league"] == "Standard"
    assert data["budget_div"] == 25.0
    assert len(data["opportunities"]) == 1
    assert data["opportunities"][0]["path"][1] == "Greater Chaos Orb"

    item_resp = client.get("/api/item?item=greater")
    assert item_resp.status_code == 200
    assert item_resp.json()["name"] == "Greater Chaos Orb"
