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


def test_web_realtime_ocr_push_claims_history_and_budget_check(tmp_path):
    store = MarketStore(tmp_path / "realtime.db")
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
                lowest_stock_base=10.0,
                lowest_stock_quote=500.0,
                highest_stock_base=50.0,
                highest_stock_quote=2000.0,
            ),
            MarketPair(
                base_id="expensive-mirror-shard",
                quote_id="divine",
                base_name="Expensive Mirror Shard",
                quote_name="Divine Orb",
                category="currency",
                volume_base=20.0,
                volume_quote=1800.0,
                vwap_rate=90.0,
                low_rate=85.0,
                high_rate=95.0,
                source="hybrid",
                lowest_stock_base=2.0,
                lowest_stock_quote=180.0,
                highest_stock_base=5.0,
                highest_stock_quote=450.0,
            ),
        ],
        item_prices_exalt={"greater-chaos-orb": 75.0, "expensive-mirror-shard": 90.0 * 1200.0},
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

    # Push a valid live OCR book
    push_ok = client.post(
        "/api/ocr/push",
        headers={"Tailscale-User-Name": "Agung"},
        json={
            "league": "Standard",
            "have_id": "greater-chaos-orb",
            "want_id": "exalted",
            "have_name": "Greater Chaos Orb",
            "want_name": "Exalted Orb",
            "tiers": [{"have_amount": 1.0, "want_amount": 80.0, "stock_available": 1500}],
        },
    )
    assert push_ok.status_code == 200
    assert push_ok.json()["accepted"] is True
    assert push_ok.json()["quarantined"] is False
    assert push_ok.json()["book"]["submitted_by"] == "Agung"

    # Push a wild outlier OCR book -> quarantined
    push_bad = client.post(
        "/api/ocr/push",
        json={
            "league": "Standard",
            "have_id": "greater-chaos-orb",
            "want_id": "exalted",
            "tiers": [{"have_amount": 1.0, "want_amount": 800.0, "stock_available": 100}],
        },
    )
    assert push_bad.status_code == 200
    assert push_bad.json()["accepted"] is False
    assert push_bad.json()["quarantined"] is True

    books_resp = client.get("/api/ocr/books")
    assert books_resp.status_code == 200
    assert len(books_resp.json()["books"]) == 1

    reject_resp = client.post(
        "/api/ocr/reject",
        json={"league": "Standard", "have_id": "greater-chaos-orb", "want_id": "exalted"},
    )
    assert reject_resp.status_code == 200
    assert reject_resp.json()["deleted"] is True

    # Budget check filters out 90-Div item when budget is 50 Div
    board_checked = client.get("/api/board?strategy=patient_wall&budget=50&budget_check=true&min_roi=1")
    assert board_checked.status_code == 200
    bdata = board_checked.json()
    assert bdata["strategy"] == "patient_wall"
    assert bdata["budget_check"] is True
    assert bdata["opportunities"][0]["category"] == "currency"
    names = [o["path"][1] for o in bdata["opportunities"]]
    assert "Greater Chaos Orb" in names
    assert "Expensive Mirror Shard" not in names

    # Claims & history endpoints
    opp_id = bdata["opportunities"][0]["opportunity_id"]
    claim_resp = client.post(
        "/api/claims/toggle",
        headers={"Tailscale-User-Name": "Teammate"},
        json={"opportunity_id": opp_id},
    )
    assert claim_resp.status_code == 200
    assert claim_resp.json()["claimed"] is True
    assert claim_resp.json()["claims"][0]["claimed_by"] == "Teammate"

    hist_resp = client.get("/api/history?have=Greater+Chaos+Orb&want=Exalted+Orb")
    assert hist_resp.status_code == 200
    assert len(hist_resp.json()["points"]) == 1


def test_web_profile_colored_claims_volume_surges_and_ocr_plan(tmp_path):
    store = MarketStore(tmp_path / "features.db")
    prior = MarketSnapshot(
        timestamp=1734000000,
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
                volume_base=400.0,
                volume_quote=30000.0,
                vwap_rate=75.0,
                low_rate=70.0,
                high_rate=80.0,
                source="hybrid",
            )
        ],
        item_prices_exalt={"greater-chaos-orb": 75.0},
    )
    curr = MarketSnapshot(
        timestamp=1734003600,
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
                volume_base=1200.0,
                volume_quote=90000.0,
                vwap_rate=75.0,
                low_rate=70.0,
                high_rate=80.0,
                source="hybrid",
                lowest_stock_base=10.0,
                lowest_stock_quote=500.0,
                highest_stock_base=50.0,
                highest_stock_quote=2000.0,
            ),
            MarketPair(
                base_id="mirror-of-kalandra",
                quote_id="divine",
                base_name="Mirror of Kalandra",
                quote_name="Divine Orb",
                category="currency",
                volume_base=2.0,
                volume_quote=2000.0,
                vwap_rate=1000.0,
                low_rate=980.0,
                high_rate=1020.0,
                source="hybrid",
            ),
        ],
        item_prices_exalt={
            "greater-chaos-orb": 75.0,
            "mirror-of-kalandra": 1000.0 * 1200.0,
        },
    )
    store.save_snapshot(prior)
    store.save_snapshot(curr)
    app = create_web_app(
        store=store,
        provider=None,
        scanner=MarketScanner(),
        icon_manager=IconManager(tmp_path / "icons"),
    )
    client = TestClient(app)

    # Profile persistence & color binding
    prof_resp = client.post(
        "/api/profile",
        headers={"X-Forwarded-For": "100.64.0.42"},
        json={"display_name": "Agung", "color": "#38bdf8"},
    )
    assert prof_resp.status_code == 200
    assert prof_resp.json()["identity"]["name"] == "Agung"
    assert prof_resp.json()["identity"]["color"] == "#38bdf8"
    assert prof_resp.json()["identity"]["ip"] == "100.64.0.42"

    me_resp = client.get("/api/me", headers={"X-Forwarded-For": "100.64.0.42"})
    assert me_resp.status_code == 200
    assert me_resp.json()["identity"]["name"] == "Agung"

    # Board volume_surges excludes whale Mirror and boosts Greater Chaos Orb (3x surge)
    board = client.get("/api/board?skip_thin_walls=false").json()
    assert board["skip_thin_walls"] is False
    surges = board["highlights"]["volume_surges"]
    assert len(surges) >= 1
    assert surges[0]["item"] == "Greater Chaos Orb"
    assert surges[0]["surge_mult"] >= 2.5

    # Colored claim pill
    opp_id = board["opportunities"][0]["opportunity_id"]
    claim = client.post(
        "/api/claims/toggle",
        headers={"X-Forwarded-For": "100.64.0.42"},
        json={"opportunity_id": opp_id, "user_name": "Agung"},
    ).json()
    assert claim["claims"][0]["claimed_by_color"] == "#38bdf8"

    # /api/ocr/plan computes TradePlan without requiring cv2
    plan_resp = client.post(
        "/api/ocr/plan",
        json={
            "want_name": "Chaos Orb",
            "have_name": "Divine Orb",
            "available_tiers": [
                {"left": 5.10, "right": 1.0, "stock": 2091, "bbox": [10, 20, 80, 18]},
                {"left": 5.00, "right": 1.0, "stock": 95},
            ],
            "competing_tiers": [
                {"left": 5.20, "right": 1.0, "stock": 75},
                {"left": 6.00, "right": 1.0, "stock": 4399},
            ],
            "strategy": "fast_undercut",
            "budget_div": 50.0,
            "push_live": True,
        },
    )
    assert plan_resp.status_code == 200
    pdata = plan_resp.json()
    assert pdata["status"] == "OK"
    assert pdata["plan"]["verdict"] == "FLIP"
    assert pdata["push_result"]["accepted"] is True


def test_web_multi_currency_budget_and_beginner_fields(tmp_path):
    store = MarketStore(tmp_path / "multicur.db")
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
    app = create_web_app(
        store=store,
        provider=None,
        scanner=MarketScanner(),
        icon_manager=IconManager(tmp_path / "icons"),
    )
    client = TestClient(app)

    resp = client.get("/api/board?budget=120&budget_currency=exalt")
    assert resp.status_code == 200
    data = resp.json()
    assert data["budget_currency"] == "exalt"
    assert data["budget_amount"] == 120.0
    assert abs(data["budget_div"] - 0.1) < 1e-6
    assert len(data["currency_options"]) >= 2
    assert len(data["opportunities"]) >= 1
    opp = data["opportunities"][0]
    assert opp["safety_grade"] in ("SAFE", "CAUTION", "RISKY")
    assert opp["speed_label"] in ("FAST", "MED", "SLOW")
    assert "est_profit_chaos" in opp

    chaos_resp = client.get("/api/board?budget=6&budget_currency=chaos")
    assert chaos_resp.status_code == 200
    cdata = chaos_resp.json()
    assert cdata["budget_currency"] == "chaos"
    assert abs(cdata["budget_div"] - 1.0) < 1e-6
