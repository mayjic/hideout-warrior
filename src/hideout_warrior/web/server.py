"""FastAPI gilded Web GUI server for private Tailscale market analytics."""

from __future__ import annotations

import asyncio
from dataclasses import asdict, replace
from datetime import datetime, timezone
import os
from pathlib import Path
import time
from typing import Any

from fastapi import Body, FastAPI, HTTPException, Query, Request, WebSocket, WebSocketDisconnect
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import FileResponse, HTMLResponse
from fastapi.staticfiles import StaticFiles

from hideout_warrior import __version__
from hideout_warrior.bot.icons import IconManager
from hideout_warrior.market.hybrid_provider import HybridProvider
from hideout_warrior.market.models import LiveOrderBook, MarketSnapshot
from hideout_warrior.market.scanner import (
    MarketScanner,
    get_live_book_ttl_seconds,
    validate_ocr_against_vwap,
)
from hideout_warrior.market.store import PROFILE_COLORS, MarketStore
from hideout_warrior.execution import canonical_anchor, simulate_route_execution
from hideout_warrior.models import OrderBook, TradeTier
from hideout_warrior.parser import clean_currency_label
from hideout_warrior.strategy import build_trade_plan

_DASHBOARD_HTML = """<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>Hideout Warrior — Market Desk</title>
<style>
  :root {
    --bg: #0d0b09;
    --panel: #16120f;
    --inset: #1f1914;
    --gold-bright: #e3c47a;
    --gold-mid: #c8a96e;
    --gold-border: #6e552c;
    --text: #ebe0cc;
    --muted: #9c8d77;
    --green: #4ade80;
    --amber: #fbbf24;
    --red: #f87171;
    --cyan: #38bdf8;
  }
  * { box-sizing: border-box; }
  body {
    margin: 0;
    background: radial-gradient(circle at top, #1b150f 0%, var(--bg) 55%);
    color: var(--text);
    font-family: "Segoe UI", system-ui, -apple-system, sans-serif;
    padding: 20px;
  }
  .wrap { max-width: 1240px; margin: 0 auto; }
  .header {
    display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center;
    background: var(--panel); border: 1px solid var(--gold-mid); border-radius: 6px;
    padding: 16px 20px; margin-bottom: 14px; gap: 12px;
  }
  .title { color: var(--gold-bright); font-size: 22px; font-weight: 700; letter-spacing: 1.5px; }
  .sub { color: var(--muted); font-size: 13px; margin-top: 4px; }
  .pulse { display: flex; gap: 16px; flex-wrap: wrap; font-size: 14px; }
  .pulse span { background: var(--inset); border: 1px solid var(--gold-border); padding: 6px 10px; border-radius: 4px; }
  .controls {
    display: flex; flex-wrap: wrap; gap: 10px; align-items: end;
    background: var(--panel); border: 1px solid var(--gold-border); border-radius: 6px;
    padding: 12px 16px; margin-bottom: 14px;
  }
  .field { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--muted); }
  select, input, button {
    background: var(--inset); color: var(--text); border: 1px solid var(--gold-border);
    border-radius: 4px; padding: 7px 10px; font-size: 13px;
  }
  button {
    background: linear-gradient(#594322, #332512); border-color: var(--gold-mid);
    color: #f7e6b7; font-weight: 600; cursor: pointer;
  }
  button:hover { border-color: var(--gold-bright); }
  .highlights {
    display: grid; grid-template-columns: repeat(auto-fit, minmax(280px, 1fr)); gap: 12px;
    margin-bottom: 14px;
  }
  .card {
    background: var(--panel); border: 1px solid var(--gold-border); border-radius: 6px; padding: 12px 16px;
  }
  .card h3 { margin: 0 0 8px 0; font-size: 13px; color: var(--gold-mid); letter-spacing: 0.8px; text-transform: uppercase; }
  .pill-list { display: flex; flex-wrap: wrap; gap: 6px; font-size: 12px; }
  .chip { background: var(--inset); border: 1px solid var(--gold-border); padding: 4px 8px; border-radius: 4px; }
  table {
    width: 100%; border-collapse: collapse; background: var(--panel);
    border: 1px solid var(--gold-border); border-radius: 6px; overflow: hidden;
  }
  th {
    text-align: left; font-size: 12px; color: var(--gold-mid); background: #211a12;
    padding: 10px 12px; border-bottom: 1px solid var(--gold-border); letter-spacing: 0.6px;
    cursor: pointer; user-select: none;
  }
  td { padding: 10px 12px; border-bottom: 1px solid #2b2218; font-size: 13px; vertical-align: middle; }
  tr:hover td { background: #1d1712; }
  .pair-cell { display: flex; align-items: center; gap: 10px; font-weight: 600; }
  .pair-cell img { width: 26px; height: 26px; border-radius: 4px; background: #0d0b09; }
  .pos { color: var(--green); font-weight: 700; }
  .gold { color: var(--gold-bright); font-weight: 700; }
  .muted { color: var(--muted); }
  .sig {
    display: inline-block; font-size: 11px; font-weight: 700; padding: 2px 6px;
    border-radius: 4px; margin-right: 4px; border: 1px solid;
  }
  .sig-Surge { background: #16412a; color: var(--green); border-color: var(--green); }
  .sig-Spike { background: #10384e; color: var(--cyan); border-color: var(--cyan); }
  .sig-Drying { background: #4a3410; color: var(--amber); border-color: var(--amber); }
  .sig-Dump { background: #4e1a1a; color: var(--red); border-color: var(--red); }
  .sig-Persist { background: #382c16; color: var(--gold-bright); border-color: var(--gold-mid); }
  .legs-row td { background: #120e0b; color: var(--muted); font-size: 12px; padding: 8px 16px; }
</style>
</head>
<body>
<div class="wrap">
  <div class="header">
    <div>
      <div class="title">HIDEOUT WARRIOR — MARKET DESK</div>
      <div class="sub" id="metaSub">Loading market snapshot...</div>
    </div>
    <div class="pulse" id="pulseBar"></div>
  </div>

  <div class="controls">
    <div class="field">
      <label>Source</label>
      <select id="srcSel">
        <option value="hybrid">Hybrid (GGG + poe2scout)</option>
        <option value="ggg">GGG Official Hourly</option>
        <option value="poe2scout">poe2scout Intra-Hour</option>
      </select>
    </div>
    <div class="field">
      <label>Mode</label>
      <select id="modeSel">
        <option value="both">Both (Limit + VWAP)</option>
        <option value="spread">Passive Limit Spreads</option>
        <option value="vwap">Conservative VWAP Arb</option>
      </select>
    </div>
    <div class="field">
      <label>Max Hops</label>
      <select id="stepsSel">
        <option value="2">2</option>
        <option value="3" selected>3</option>
        <option value="4">4</option>
        <option value="5">5</option>
      </select>
    </div>
    <div class="field">
      <label>Budget (Div, blank = 1 Div view)</label>
      <input id="budgetInp" type="number" step="0.5" min="0" placeholder="General (per 1 Div)" />
    </div>
    <div class="field" style="flex:1; min-width:160px;">
      <label>Filter Item</label>
      <input id="searchInp" type="text" placeholder="Search currency, omen, catalyst..." />
    </div>
    <button onclick="loadBoard(false)">Apply</button>
    <button onclick="loadBoard(true)">Live Refresh</button>
  </div>

  <div class="highlights">
    <div class="card">
      <h3>Hottest Liquidity</h3>
      <div class="pill-list" id="hotList"><span class="muted">--</span></div>
    </div>
    <div class="card">
      <h3>Dumping Watch (&gt;5% Drop)</h3>
      <div class="pill-list" id="dumpList"><span class="muted">--</span></div>
    </div>
  </div>

  <table>
    <thead>
      <tr>
        <th>#</th>
        <th>Pair / Route</th>
        <th>Type</th>
        <th>ROI %</th>
        <th id="profitHdr">Per 1 Div</th>
        <th>Safe Cap</th>
        <th>Persist</th>
        <th>Winrate</th>
        <th>Signals</th>
      </tr>
    </thead>
    <tbody id="tbody"></tbody>
  </table>
</div>

<script>
async function loadBoard(forceRefresh) {
  const src = document.getElementById('srcSel').value;
  const mode = document.getElementById('modeSel').value;
  const steps = document.getElementById('stepsSel').value;
  const budget = document.getElementById('budgetInp').value.trim();
  const q = document.getElementById('searchInp').value.trim();
  const params = new URLSearchParams({ source: src, mode: mode, steps: steps });
  if (budget && Number(budget) > 0) params.set('budget', budget);
  if (q) params.set('q', q);
  if (forceRefresh) params.set('refresh', 'true');

  const res = await fetch('/api/board?' + params.toString());
  const data = await res.json();

  document.getElementById('metaSub').textContent =
    `League: ${data.league}  •  Source: ${data.source.toUpperCase()}  •  Updated: ${data.updated_utc}  •  ${data.opportunities.length} opportunities`;

  const h = data.highlights || {};
  document.getElementById('pulseBar').innerHTML =
    `<span>1 Div = <b>${h.divine_to_exalt || '--'}</b> Ex</span>` +
    `<span>1 Chaos = <b>${h.chaos_to_exalt || '--'}</b> Ex</span>`;

  const hotEl = document.getElementById('hotList');
  hotEl.innerHTML = (h.hottest_liquidity || []).length
    ? h.hottest_liquidity.map(x => `<span class="chip">${x[0]} <b>${x[1]} Div/h</b></span>`).join('')
    : '<span class="muted">No volume data yet</span>';

  const dumpEl = document.getElementById('dumpList');
  dumpEl.innerHTML = (h.dumping_watch || []).length
    ? h.dumping_watch.map(x => `<span class="chip" style="color:var(--red)">${x[0]} <b>${x[1]}%</b></span>`).join('')
    : '<span class="muted">None dropping &gt;5%</span>';

  const hasBudget = Boolean(data.budget_div && data.budget_div > 0);
  document.getElementById('profitHdr').textContent = hasBudget ? `Est Profit (${data.budget_div} Div)` : 'Per 1 Div';

  const tbody = document.getElementById('tbody');
  if (!data.opportunities.length) {
    tbody.innerHTML = '<tr><td colspan="9" class="muted">No matching opportunities found.</td></tr>';
    return;
  }

  tbody.innerHTML = data.opportunities.map((o, idx) => {
    const label = o.kind === 'spread' && o.path.length >= 2 ? `${o.path[1]} / ${o.path[0]}` : o.path.join(' → ');
    const typeTag = o.kind === 'spread' ? 'Limit' : (o.pricing_mode === 'passive_limit' ? 'Cycle' : 'VWAP');
    const iconHtml = o.icon_src ? `<img src="${o.icon_src}" alt="" />` : '';
    const profitStr = hasBudget ? `+${o.est_profit_div.toFixed(2)} Div` : `+${o.profit_per_div.toFixed(3)} Div`;
    const sigs = (o.signals || []).map(s => `<span class="sig sig-${s}">${s.toUpperCase()}</span>`).join('');
    const winCol = o.trend_winrate_pct >= 75 ? 'var(--green)' : (o.trend_winrate_pct >= 55 ? 'var(--amber)' : 'var(--red)');
    const legsTxt = (o.leg_summaries || []).join('  |  ') + (o.drift_warning ? `  •  ⚠️ ${o.drift_warning}` : '');
    return `
      <tr onclick="document.getElementById('leg-${idx}').style.display = document.getElementById('leg-${idx}').style.display === 'none' ? 'table-row' : 'none'" style="cursor:pointer">
        <td class="gold">${idx + 1}</td>
        <td><div class="pair-cell">${iconHtml}<span>${label}</span></div></td>
        <td class="muted">${typeTag}</td>
        <td class="pos">+${o.roi_pct.toFixed(2)}%</td>
        <td class="gold">${profitStr}</td>
        <td>${o.max_safe_cap_div.toFixed(0)} Div/h</td>
        <td>${o.persistence_hits}/${o.persistence_window} <span class="muted">(${o.spread_trend})</span></td>
        <td style="color:${winCol};font-weight:700">${o.trend_winrate_pct.toFixed(0)}%</td>
        <td>${sigs}</td>
      </tr>
      <tr id="leg-${idx}" class="legs-row" style="display:none">
        <td colspan="9">${legsTxt}</td>
      </tr>
    `;
  }).join('');
}

loadBoard(false);
</script>
</body>
</html>
"""


class _WsHub:
    """Tracks connected WebSocket browsers for instant Tailscale live updates."""

    def __init__(self) -> None:
        self._clients: set[WebSocket] = set()

    async def connect(self, ws: WebSocket) -> None:
        await ws.accept()
        self._clients.add(ws)

    def disconnect(self, ws: WebSocket) -> None:
        self._clients.discard(ws)

    async def broadcast(self, payload: dict[str, Any]) -> None:
        stale: list[WebSocket] = []
        for ws in list(self._clients):
            try:
                await ws.send_json(payload)
            except Exception:
                stale.append(ws)
        for ws in stale:
            self._clients.discard(ws)


def _find_web_dist() -> Path | None:
    candidates = [
        Path(__file__).resolve().parents[3] / "web" / "dist",
        Path.cwd() / "web" / "dist",
    ]
    for cand in candidates:
        if (cand / "index.html").is_file():
            return cand
    return None


def _extract_client_ip(request: Request) -> str:
    fwd = (request.headers.get("X-Forwarded-For") or "").strip()
    if fwd:
        return fwd.split(",")[0].strip()
    if request.client and request.client.host:
        return str(request.client.host).strip()
    return "local"


def _resolve_user_identity(request: Request, store: MarketStore) -> dict[str, Any]:
    name = (
        request.headers.get("Tailscale-User-Name")
        or request.headers.get("tailscale-user-name")
        or ""
    ).strip()
    login = (
        request.headers.get("Tailscale-User-Login")
        or request.headers.get("tailscale-user-login")
        or ""
    ).strip()
    ip = _extract_client_ip(request)
    if name or login:
        client_key = login or f"ts-name:{name.lower()}"
        default_name = name or login.split("@")[0]
        prof = store.get_or_create_profile(client_key, default_name=default_name)
        return {
            "name": prof["display_name"],
            "login": login or None,
            "ip": ip,
            "color": prof["color"],
            "source": "tailscale",
        }
    parts = ip.split(".")
    if len(parts) == 4 and parts[0] == "100":
        default_name = f"Trader-{parts[-1]}"
    elif ip in ("127.0.0.1", "::1", "localhost", "testclient", "local"):
        default_name = "Host-Trader"
    else:
        default_name = f"Trader-{ip.split('.')[-1]}" if "." in ip else "Trader"
    client_key = f"ip:{ip}"
    prof = store.get_or_create_profile(client_key, default_name=default_name)
    return {
        "name": prof["display_name"],
        "login": None,
        "ip": ip,
        "color": prof["color"],
        "source": "ip_profile",
    }


def _enrich_claims(claims: list[Any], store: MarketStore) -> list[dict[str, Any]]:
    color_map = store.get_profile_color_map()
    out: list[dict[str, Any]] = []
    for c in claims:
        d = asdict(c) if not isinstance(c, dict) else dict(c)
        name_low = str(d.get("claimed_by") or "").strip().lower()
        d["claimed_by_color"] = color_map.get(name_low, PROFILE_COLORS[0])
        out.append(d)
    return out


def _resolve_currency_icon_src(
    keys: tuple[str, ...],
    icon_manager: IconManager,
    snap: MarketSnapshot | None,
) -> str | None:
    for k in keys:
        cached = icon_manager.get_cached_path(k)
        if cached is not None:
            return f"/icons/{cached.name}"
    if snap and snap.item_icons:
        for k in keys:
            if k in snap.item_icons:
                return snap.item_icons[k]
    return None


def _enrich_live_book(book: LiveOrderBook, now_ts: int) -> dict[str, Any]:
    ttl = get_live_book_ttl_seconds(book.have_id, book.want_id)
    age = max(0, now_ts - int(book.captured_at))
    rem = max(0, ttl - age)
    d = asdict(book)
    d["ttl_seconds"] = ttl
    d["age_seconds"] = age
    d["remaining_seconds"] = rem
    d["is_fresh"] = (not book.quarantined) and (age <= ttl)
    return d


def _resolve_bridge_info(
    store: MarketStore,
    snap: Any,
    history: list[Any],
    eff_league: str,
    from_anchor: str | None,
    to_anchor: str | None,
) -> dict[str, Any] | None:
    if not from_anchor or not to_anchor or from_anchor == to_anchor:
        return None

    def _anchor_exalt(s_obj: Any, anchor: str) -> float:
        if anchor == "divine":
            v = float(getattr(s_obj, "divine_to_exalt", 0.0) or 0.0)
            return v if v > 0 else 100.0
        if anchor == "chaos":
            v = float(getattr(s_obj, "chaos_to_exalt", 0.0) or 0.0)
            return v if v > 0 else 4.0
        return 1.0

    rate_val: float | None = None
    source_lbl = "Snapshot"
    now_s = int(time.time())
    try:
        live_books = store.get_live_order_books(eff_league, include_quarantined=False)
        for lb in live_books:
            ts_u = int(getattr(lb, "captured_at", 0) or 0)
            if now_s - ts_u > 300:
                continue
            ha = canonical_anchor(str(getattr(lb, "have_name", "") or getattr(lb, "have_id", "")))
            wa = canonical_anchor(str(getattr(lb, "want_name", "") or getattr(lb, "want_id", "")))
            br = float(getattr(lb, "best_ratio", 0.0) or 0.0)
            if br > 0 and ha == from_anchor and wa == to_anchor:
                rate_val = br
                source_lbl = "Live OCR"
                break
    except Exception:
        pass

    if rate_val is None:
        if snap is not None:
            rate_val = _anchor_exalt(snap, from_anchor) / max(1e-9, _anchor_exalt(snap, to_anchor))
            source_lbl = "Snapshot"
        elif history:
            last_h = history[-1]
            rate_val = _anchor_exalt(last_h, from_anchor) / max(1e-9, _anchor_exalt(last_h, to_anchor))
            source_lbl = "72h History"
        else:
            ex_from = 100.0 if from_anchor == "divine" else (4.0 if from_anchor == "chaos" else 1.0)
            ex_to = 100.0 if to_anchor == "divine" else (4.0 if to_anchor == "chaos" else 1.0)
            rate_val = ex_from / max(1e-9, ex_to)
            source_lbl = "Default"

    avg_24h: float | None = None
    recent = history[-24:] if history else []
    if recent:
        vals = [
            _anchor_exalt(h, from_anchor) / max(1e-9, _anchor_exalt(h, to_anchor))
            for h in recent
        ]
        if vals:
            avg_24h = sum(vals) / len(vals)

    return {"rate": rate_val, "source": source_lbl, "avg_24h": avg_24h}


def create_web_app(
    store: MarketStore,
    provider: HybridProvider | None,
    scanner: MarketScanner,
    icon_manager: IconManager,
) -> FastAPI:
    """Create the FastAPI application serving the gilded Market Desk Web GUI."""
    app = FastAPI(title="Hideout Warrior Market Desk", version=__version__)
    app.add_middleware(
        CORSMiddleware,
        allow_origins=["*"],
        allow_credentials=False,
        allow_methods=["*"],
        allow_headers=["*"],
    )
    ws_hub = _WsHub()
    web_dist = _find_web_dist()

    if web_dist is not None and (web_dist / "assets").is_dir():
        app.mount(
            "/assets",
            StaticFiles(directory=str(web_dist / "assets")),
            name="web-assets",
        )

    @app.get("/", response_class=HTMLResponse)
    async def index():
        if web_dist is not None and (web_dist / "index.html").is_file():
            return FileResponse(
                web_dist / "index.html",
                media_type="text/html",
                headers={
                    "Cache-Control": "no-store, no-cache, must-revalidate",
                    "Pragma": "no-cache",
                },
            )
        return HTMLResponse(_DASHBOARD_HTML)

    @app.get("/api/me")
    async def api_me(request: Request) -> dict[str, Any]:
        return {
            "identity": _resolve_user_identity(request, store),
            "profile_colors": PROFILE_COLORS,
            "version": __version__,
        }

    @app.get("/api/leagues")
    async def api_leagues() -> dict[str, Any]:
        cfg = store.get_config()
        default_league = (cfg.league or "Standard").strip() or "Standard"
        leagues: list[str] = []
        if provider is not None:
            try:
                raw_leagues = await asyncio.to_thread(provider.scout.client.fetch_leagues)
                for entry in raw_leagues:
                    name = str(getattr(entry, "name", "") or "").strip()
                    if name and name not in leagues:
                        leagues.append(name)
            except Exception:
                pass
        for fallback in (default_league, "Standard"):
            if fallback and fallback not in leagues:
                leagues.append(fallback)
        return {
            "leagues": leagues,
            "default_league": default_league,
        }

    @app.post("/api/profile")
    async def api_profile(
        request: Request,
        payload: dict[str, Any] = Body(...),
    ) -> dict[str, Any]:
        current = _resolve_user_identity(request, store)
        client_key = (
            current["login"]
            if current.get("login")
            else f"ip:{current.get('ip') or 'local'}"
        )
        display_name = str(payload.get("display_name") or current["name"]).strip()
        color = payload.get("color")
        updated = store.update_profile(
            client_key=client_key,
            display_name=display_name,
            color=str(color) if color else None,
        )
        identity = {
            "name": updated["display_name"],
            "login": current.get("login"),
            "ip": current.get("ip"),
            "color": updated["color"],
            "source": current["source"],
        }
        claims_out = _enrich_claims(store.get_active_claims(), store)
        await ws_hub.broadcast({"type": "claims_updated", "claims": claims_out})
        return {"identity": identity, "profile_colors": PROFILE_COLORS}

    @app.websocket("/ws")
    async def websocket_endpoint(ws: WebSocket) -> None:
        await ws_hub.connect(ws)
        try:
            await ws.send_json({"type": "hello", "ts": int(time.time())})
            while True:
                await ws.receive_text()
        except WebSocketDisconnect:
            ws_hub.disconnect(ws)
        except Exception:
            ws_hub.disconnect(ws)

    @app.get("/icons/{filename}")
    async def serve_icon(filename: str) -> FileResponse:
        safe_name = Path(filename).name
        target = icon_manager.icons_dir / safe_name
        if not target.exists():
            raise HTTPException(status_code=404, detail="Icon not cached")
        return FileResponse(target, media_type="image/png")

    @app.get("/api/board")
    async def api_board(
        source: str | None = Query(default=None),
        mode: str = Query(default="both"),
        strategy: str = Query(default="fast_undercut"),
        steps: int | None = Query(default=None, ge=2, le=5),
        budget: float | None = Query(default=None, gt=0),
        budget_currency: str = Query(default="divine"),
        budget_check: bool = Query(default=False),
        skip_thin_walls: bool = Query(default=True),
        min_roi: float | None = Query(default=None, ge=0),
        league: str | None = Query(default=None),
        q: str = Query(default=""),
        refresh: bool = Query(default=False),
    ) -> dict[str, Any]:
        cfg = store.get_config()
        eff_cfg = replace(cfg, min_roi_pct=float(min_roi)) if min_roi is not None else cfg
        eff_league = (league or cfg.league).strip() or "Standard"
        eff_source = source if source in ("hybrid", "ggg", "poe2scout") else cfg.source
        eff_strategy = (
            strategy
            if strategy in ("fast_undercut", "match_top", "patient_wall", "instant_sweep")
            else "fast_undercut"
        )
        raw_bc = (budget_currency or "divine").strip().lower()
        eff_budget_currency = raw_bc if raw_bc in ("exalt", "chaos", "divine") else "divine"
        history = store.get_recent_snapshots(eff_league, limit_hours=72)
        now_ts = int(time.time())
        raw_books = store.get_live_order_books(eff_league, include_quarantined=True)
        enriched_books = [_enrich_live_book(b, now_ts) for b in raw_books]
        active_claims = _enrich_claims(store.get_active_claims(now_ts=now_ts), store)

        snap = None
        if not refresh and history and eff_source in ("hybrid", "ggg"):
            snap = history[-1]
            if provider is not None and not snap.item_icons:
                try:
                    snap.item_icons = await asyncio.to_thread(
                        provider.scout.build_icon_map, eff_league
                    )
                except Exception:
                    pass
        elif provider is not None:
            snap = await asyncio.to_thread(provider.get_snapshot, eff_source, eff_league)
            if eff_source in ("hybrid", "ggg") and snap.pairs:
                store.save_snapshot(snap)
                history = store.get_recent_snapshots(eff_league, limit_hours=72)

        if snap is None:
            return {
                "league": eff_league,
                "source": eff_source,
                "strategy": eff_strategy,
                "budget_div": cfg.budget_div,
                "budget_currency": eff_budget_currency,
                "budget_amount": budget if budget is not None else cfg.budget_div,
                "budget_check": budget_check,
                "skip_thin_walls": skip_thin_walls,
                "updated_utc": "No snapshots yet",
                "highlights": {
                    "divine_to_exalt": 100.0,
                    "chaos_to_exalt": 4.0,
                    "div_ex_change_pct": None,
                    "divine_icon_src": _resolve_currency_icon_src(("divine", "divine-orb"), icon_manager, None),
                    "chaos_icon_src": _resolve_currency_icon_src(("chaos", "chaos-orb"), icon_manager, None),
                    "exalt_icon_src": _resolve_currency_icon_src(("exalted", "exalt", "exalted-orb"), icon_manager, None),
                    "hottest_liquidity": [],
                    "volume_surges": [],
                    "dumping_watch": [],
                },
                "opportunities": [],
                "currency_options": [],
                "live_books": enriched_books,
                "stale_wanted_legs": [],
                "claims": active_claims,
                "available_sources": ["hybrid", "ggg", "poe2scout"],
            }

        div_ex = snap.divine_to_exalt if snap.divine_to_exalt > 0 else 100.0
        chaos_ex = snap.chaos_to_exalt if snap.chaos_to_exalt > 0 else 4.0
        if budget is not None:
            if eff_budget_currency == "exalt":
                eff_budget_div: float | None = float(budget) / div_ex
            elif eff_budget_currency == "chaos":
                eff_budget_div = (float(budget) * chaos_ex) / div_ex
            else:
                eff_budget_div = float(budget)
        else:
            eff_budget_div = cfg.budget_div

        prior = [h for h in history if h.timestamp < snap.timestamp]
        opps = scanner.find_top_opportunities(
            snapshot=snap,
            history_snapshots=prior,
            cfg=eff_cfg,
            mode=mode,
            max_steps=steps,
            budget_div=eff_budget_div,
            strict_alert_gates=False,
            limit=60,
            live_books=raw_books,
            strategy=eff_strategy,
            enforce_budget_check=budget_check,
            now_ts=now_ts,
            skip_thin_walls=skip_thin_walls,
        )
        if q.strip():
            needle = q.strip().lower()
            opps = [
                o
                for o in opps
                if any(needle in part.lower() for part in o.path)
            ]

        cat_by_id = {p.base_id.lower(): p.category for p in snap.pairs if p.category}
        highlights = scanner.compute_market_highlights(snap, prior)
        recent_24 = history[-24:] if history else []
        div_vals = [float(h.divine_to_exalt) for h in recent_24 if getattr(h, "divine_to_exalt", 0) > 0]
        chaos_vals = [float(h.chaos_to_exalt) for h in recent_24 if getattr(h, "chaos_to_exalt", 0) > 0]
        highlights["divine_to_exalt_24h_avg"] = round(sum(div_vals) / len(div_vals), 2) if div_vals else None
        highlights["chaos_to_exalt_24h_avg"] = round(sum(chaos_vals) / len(chaos_vals), 2) if chaos_vals else None
        div_series = highlights.get("div_ex_series") or []
        if len(div_series) >= 2 and float(div_series[0]) > 0:
            highlights["div_ex_change_pct"] = round(
                ((float(div_series[-1]) - float(div_series[0])) / float(div_series[0])) * 100.0,
                1,
            )
        else:
            highlights["div_ex_change_pct"] = None
        highlights["divine_icon_src"] = _resolve_currency_icon_src(
            ("divine", "divine-orb", "divine orb"), icon_manager, snap
        )
        highlights["chaos_icon_src"] = _resolve_currency_icon_src(
            ("chaos", "chaos-orb", "chaos orb"), icon_manager, snap
        )
        highlights["exalt_icon_src"] = _resolve_currency_icon_src(
            ("exalted", "exalt", "exalted-orb", "exalted orb"), icon_manager, snap
        )

        # Build deduplicated currency options with icons for 8bitcn Combobox
        currency_opts_map: dict[str, dict[str, Any]] = {}
        for p in snap.pairs:
            for item_id, item_name, cat in (
                (p.base_id, p.base_name, p.category or "currency"),
                (p.quote_id, p.quote_name, "currency"),
            ):
                key_low = item_name.strip().lower()
                if not key_low or key_low in currency_opts_map:
                    continue
                icon_src = _resolve_currency_icon_src(
                    (item_id.lower(), key_low, key_low.replace(" ", "-")),
                    icon_manager,
                    snap,
                )
                currency_opts_map[key_low] = {
                    "id": item_id.lower(),
                    "name": item_name.strip(),
                    "category": cat,
                    "icon_src": icon_src,
                }
        currency_options = sorted(
            currency_opts_map.values(), key=lambda c: c["name"].lower()
        )

        stale_wanted = scanner.compute_stale_wanted_legs(opps, limit=12)
        serialized: list[dict[str, Any]] = []
        for opp in opps:
            row = asdict(opp)
            key = opp.primary_item_key or (opp.path[1] if len(opp.path) > 1 else opp.path[0])
            row["category"] = cat_by_id.get(key.lower(), "currency")
            cached = icon_manager.get_cached_path(key)
            if cached is not None:
                row["icon_src"] = f"/icons/{cached.name}"
            else:
                row["icon_src"] = opp.primary_icon_url

            if "Dump" in opp.signals or opp.trend_winrate_pct < 50:
                safety_grade = "RISKY"
                safety_reason = "Price dropping or low winrate — wait"
            elif opp.trend_winrate_pct >= 70 and opp.bottleneck_vol_div >= 25.0:
                safety_grade = "SAFE"
                safety_reason = f"High volume & steady ({opp.persistence_hits}/{opp.persistence_window} hrs)"
            else:
                safety_grade = "CAUTION"
                safety_reason = "Moderate volume / verify Alt book in-game"

            if opp.bottleneck_vol_div >= 100.0:
                speed_label = "FAST"
            elif opp.bottleneck_vol_div >= 20.0:
                speed_label = "MED"
            else:
                speed_label = "SLOW"

            row["safety_grade"] = safety_grade
            row["safety_reason"] = safety_reason
            row["speed_label"] = speed_label
            row["est_profit_chaos"] = (opp.est_profit_exalt / chaos_ex) if chaos_ex > 0 else 0.0
            row["profit_per_unit_in_budget_currency"] = opp.roi_pct / 100.0
            serialized.append(row)

        updated_utc = datetime.fromtimestamp(snap.timestamp, tz=timezone.utc).strftime(
            "%Y-%m-%d %H:%M UTC"
        )
        return {
            "league": eff_league,
            "source": eff_source,
            "strategy": eff_strategy,
            "budget_div": eff_budget_div,
            "budget_currency": eff_budget_currency,
            "budget_amount": budget if budget is not None else eff_budget_div,
            "budget_check": budget_check,
            "skip_thin_walls": skip_thin_walls,
            "updated_utc": updated_utc,
            "highlights": highlights,
            "opportunities": serialized,
            "currency_options": currency_options,
            "live_books": enriched_books,
            "stale_wanted_legs": stale_wanted,
            "claims": active_claims,
            "available_sources": ["hybrid", "ggg", "poe2scout"],
        }

    @app.post("/api/ocr/push")
    async def api_ocr_push(
        request: Request,
        payload: dict[str, Any] = Body(...),
    ) -> dict[str, Any]:
        expected_token = (os.getenv("HIDEOUT_PUSH_TOKEN") or "").strip()
        if expected_token:
            auth = (request.headers.get("Authorization") or "").strip()
            if auth != f"Bearer {expected_token}":
                raise HTTPException(status_code=401, detail="Invalid push token")

        have_id = str(payload.get("have_id") or "").strip().lower()
        want_id = str(payload.get("want_id") or "").strip().lower()
        have_name = str(payload.get("have_name") or have_id).strip()
        want_name = str(payload.get("want_name") or want_id).strip()
        tiers = payload.get("tiers")
        if not have_id or not want_id or not isinstance(tiers, list) or not tiers:
            raise HTTPException(
                status_code=400,
                detail="Payload must include have_id, want_id, and non-empty tiers[]",
            )

        valid_tiers: list[dict[str, Any]] = []
        for t in tiers:
            if not isinstance(t, dict):
                continue
            try:
                ha = float(t.get("have_amount", 0.0))
                wa = float(t.get("want_amount", 0.0))
                st = int(t.get("stock_available", 0))
            except (TypeError, ValueError):
                continue
            if ha > 0 and wa > 0:
                valid_tiers.append(
                    {"have_amount": ha, "want_amount": wa, "stock_available": max(0, st)}
                )
        if not valid_tiers:
            raise HTTPException(status_code=400, detail="No valid positive tiers")

        cfg = store.get_config()
        league = str(payload.get("league") or cfg.league).strip() or "Standard"
        best_ratio = valid_tiers[0]["want_amount"] / valid_tiers[0]["have_amount"]
        total_stock = sum(t["stock_available"] for t in valid_tiers)
        captured_at = int(payload.get("captured_at") or time.time())
        identity = _resolve_user_identity(request, store)
        submitted_by = str(payload.get("submitted_by") or identity["name"]).strip()

        # VWAP sanity check against latest stored hourly pair
        hourly_vwap: float | None = None
        history_pts = store.get_pair_history(league, have_id, want_id, limit_hours=6)
        if not history_pts:
            history_pts = store.get_pair_history(league, have_name, want_name, limit_hours=6)
        if history_pts:
            hourly_vwap = float(history_pts[-1]["rate"])

        valid_ok, reason = validate_ocr_against_vwap(best_ratio, hourly_vwap)
        stored = store.upsert_live_order_book(
            LiveOrderBook(
                league=league,
                have_id=have_id,
                want_id=want_id,
                have_name=have_name,
                want_name=want_name,
                tiers=valid_tiers,
                best_ratio=best_ratio,
                total_visible_stock=float(total_stock),
                captured_at=captured_at,
                submitted_by=submitted_by,
                quarantined=not valid_ok,
                quarantine_reason=reason,
            )
        )
        await ws_hub.broadcast({"type": "board_updated", "reason": "ocr_push"})
        return {
            "accepted": not stored.quarantined,
            "quarantined": stored.quarantined,
            "reason": stored.quarantine_reason,
            "book": _enrich_live_book(stored, int(time.time())),
        }

    @app.post("/api/ocr/plan")
    async def api_ocr_plan(
        request: Request,
        payload: dict[str, Any] = Body(...),
    ) -> dict[str, Any]:
        """Compute TradePlan (+ Alt-Hop) for a desktop OCR scan and optionally push live."""
        cfg = store.get_config()
        eff_league = str(payload.get("league") or cfg.league).strip() or "Standard"
        want_name = clean_currency_label(str(payload.get("want_name") or ""))
        have_name = clean_currency_label(str(payload.get("have_name") or ""))
        strategy = str(payload.get("strategy") or "fast_undercut").strip()
        fallback_quote = str(payload.get("fallback_quote") or "exalt").strip()
        budget_val = payload.get("budget_div")
        budget = float(budget_val) if budget_val is not None else float(cfg.budget_div or 50.0)
        budget_currency = str(payload.get("budget_currency") or "divine").strip()
        auto_skip = bool(payload.get("auto_skip_thin_walls", True))

        def _to_tiers(raw_list: Any) -> list[TradeTier]:
            out: list[TradeTier] = []
            if not isinstance(raw_list, list):
                return out
            for row in raw_list:
                if not isinstance(row, dict):
                    continue
                try:
                    left = float(row.get("left", row.get("want_amount", 0.0)))
                    right = float(row.get("right", row.get("have_amount", 0.0)))
                    stock = int(row.get("stock", row.get("stock_available", 0)))
                except (TypeError, ValueError):
                    continue
                if left <= 0 or right <= 0:
                    continue
                raw_bbox = row.get("bbox")
                bbox: tuple[int, int, int, int] | None = None
                if isinstance(raw_bbox, (list, tuple)) and len(raw_bbox) == 4:
                    try:
                        bbox = (
                            int(raw_bbox[0]),
                            int(raw_bbox[1]),
                            int(raw_bbox[2]),
                            int(raw_bbox[3]),
                        )
                    except (TypeError, ValueError):
                        bbox = None
                out.append(
                    TradeTier(
                        left=left,
                        right=right,
                        stock=max(0, stock),
                        is_tail=bool(row.get("is_tail", False)),
                        bbox=bbox,
                    )
                )
            return out

        avail_tiers = _to_tiers(payload.get("available_tiers"))
        comp_tiers = _to_tiers(payload.get("competing_tiers"))
        book = OrderBook(available=avail_tiers, competing=comp_tiers)

        history = store.get_recent_snapshots(eff_league, limit_hours=72)
        snap = history[-1] if history else None
        div_rate = snap.divine_to_exalt if (snap and snap.divine_to_exalt > 0) else 100.0
        chaos_rate = snap.chaos_to_exalt if (snap and snap.chaos_to_exalt > 0) else 4.0

        def _lookup_price_exalt(item_label: str) -> float | None:
            if not snap or not item_label:
                return None
            low = item_label.strip().lower()
            for key, val in snap.item_prices_exalt.items():
                if key == low or low in key:
                    return float(val)
            for pair in snap.pairs:
                if pair.base_name.lower() == low or pair.base_id.lower() == low:
                    if pair.base_id in snap.item_prices_exalt:
                        return float(snap.item_prices_exalt[pair.base_id])
            return None

        best_avail_first = [t for t in avail_tiers if not t.is_tail] or avail_tiers
        best_comp_first = [t for t in comp_tiers if not t.is_tail] or comp_tiers
        is_rev = bool(
            best_avail_first
            and best_comp_first
            and best_avail_first[0].left > best_avail_first[0].right
            and best_comp_first[0].left > best_comp_first[0].right
        )
        primary_item = have_name if is_rev else want_name
        quote_cand = want_name if is_rev else have_name
        trend_info = (
            scanner.inspect_item(snap, history[:-1], primary_item, cfg)
            if (snap and primary_item)
            else None
        )

        b_anchor = canonical_anchor(budget_currency)
        q_anchor = canonical_anchor(quote_cand or fallback_quote)
        bridge_info = _resolve_bridge_info(store, snap, history, eff_league, b_anchor, q_anchor)

        plan = build_trade_plan(
            book=book,
            strategy=strategy,
            want_name=want_name,
            have_name=have_name,
            fallback_quote=fallback_quote,
            divine_to_exalt=div_rate,
            chaos_to_exalt=chaos_rate,
            quote_value_exalt=_lookup_price_exalt(have_name),
            want_value_exalt=_lookup_price_exalt(want_name),
            budget=budget,
            budget_currency=budget_currency,
            auto_skip_thin_walls=auto_skip,
            trend_info=trend_info,
            bridge_info=bridge_info,
        )

        push_result: dict[str, Any] | None = None
        if bool(payload.get("push_live", False)) and want_name and have_name and avail_tiers:
            expected_token = (os.getenv("HIDEOUT_PUSH_TOKEN") or "").strip()
            if expected_token:
                auth = (request.headers.get("Authorization") or "").strip()
                if auth != f"Bearer {expected_token}":
                    raise HTTPException(status_code=401, detail="Invalid push token")

            non_tail = [t for t in avail_tiers if not t.is_tail] or avail_tiers
            have_slug = "-".join(have_name.lower().split())
            want_slug = "-".join(want_name.lower().split())
            tiers_payload = [
                {"have_amount": t.right, "want_amount": t.left, "stock_available": t.stock}
                for t in non_tail
                if t.left > 0 and t.right > 0
            ]
            if tiers_payload:
                best_ratio = tiers_payload[0]["want_amount"] / tiers_payload[0]["have_amount"]
                total_stock = sum(t["stock_available"] for t in tiers_payload)
                h_pts = store.get_pair_history(eff_league, have_slug, want_slug, limit_hours=6)
                if not h_pts:
                    h_pts = store.get_pair_history(eff_league, have_name, want_name, limit_hours=6)
                vwap = float(h_pts[-1]["rate"]) if h_pts else None
                ok, reason = validate_ocr_against_vwap(best_ratio, vwap)
                identity = _resolve_user_identity(request, store)
                submitted_by = str(payload.get("submitted_by") or identity["name"]).strip()
                stored = store.upsert_live_order_book(
                    LiveOrderBook(
                        league=eff_league,
                        have_id=have_slug,
                        want_id=want_slug,
                        have_name=have_name,
                        want_name=want_name,
                        tiers=tiers_payload,
                        best_ratio=best_ratio,
                        total_visible_stock=float(total_stock),
                        captured_at=int(time.time()),
                        submitted_by=submitted_by,
                        quarantined=not ok,
                        quarantine_reason=reason,
                    )
                )
                await ws_hub.broadcast({"type": "board_updated", "reason": "ocr_plan_push"})
                push_result = {
                    "accepted": not stored.quarantined,
                    "quarantined": stored.quarantined,
                    "reason": stored.quarantine_reason,
                }

        return {
            "status": "OK" if plan is not None else "NO_READ",
            "want_name": want_name,
            "have_name": have_name,
            "divine_to_exalt": div_rate,
            "chaos_to_exalt": chaos_rate,
            "plan": asdict(plan) if plan is not None else None,
            "push_result": push_result,
        }

    @app.post("/api/simulate")
    async def api_simulate(payload: dict[str, Any] = Body(...)) -> dict[str, Any]:
        """Single-source-of-truth whole-integer execution simulator for WebUI."""
        cfg = store.get_config()
        eff_league = str(payload.get("league") or cfg.league).strip() or "Standard"
        legs = payload.get("legs") if isinstance(payload.get("legs"), list) else []
        try:
            budget_amount = float(payload.get("budget_amount", 50.0))
        except (TypeError, ValueError):
            budget_amount = 50.0
        budget_currency = str(payload.get("budget_currency") or "exalt").strip()

        history = store.get_recent_snapshots(eff_league, limit_hours=72)
        snap = history[-1] if history else None
        div_rate = snap.divine_to_exalt if (snap and snap.divine_to_exalt > 0) else 100.0
        chaos_rate = snap.chaos_to_exalt if (snap and snap.chaos_to_exalt > 0) else 4.0

        first_have = str(legs[0].get("have_name") or "") if legs else ""
        bridge_info = _resolve_bridge_info(
            store,
            snap,
            history,
            eff_league,
            canonical_anchor(budget_currency),
            canonical_anchor(first_have),
        )
        plan = simulate_route_execution(
            legs=legs,
            budget_amount=budget_amount,
            budget_currency=budget_currency,
            divine_to_exalt=div_rate,
            chaos_to_exalt=chaos_rate,
            bridge_info=bridge_info,
        )
        return plan.to_dict()

    @app.get("/api/ocr/books")
    async def api_ocr_books(
        league: str | None = Query(default=None),
        include_quarantined: bool = Query(default=True),
    ) -> dict[str, Any]:
        cfg = store.get_config()
        eff_league = (league or cfg.league).strip() or "Standard"
        now_ts = int(time.time())
        books = store.get_live_order_books(
            eff_league, include_quarantined=include_quarantined
        )
        return {
            "league": eff_league,
            "books": [_enrich_live_book(b, now_ts) for b in books],
        }

    @app.post("/api/ocr/reject")
    async def api_ocr_reject(payload: dict[str, Any] = Body(...)) -> dict[str, Any]:
        cfg = store.get_config()
        league = str(payload.get("league") or cfg.league).strip() or "Standard"
        have_id = str(payload.get("have_id") or "").strip()
        want_id = str(payload.get("want_id") or "").strip()
        if not have_id or not want_id:
            raise HTTPException(status_code=400, detail="Missing have_id or want_id")
        deleted = store.delete_live_order_book(league, have_id, want_id)
        if deleted:
            await ws_hub.broadcast({"type": "board_updated", "reason": "ocr_rejected"})
        return {"deleted": deleted}

    @app.get("/api/claims")
    async def api_claims() -> dict[str, Any]:
        claims = _enrich_claims(store.get_active_claims(), store)
        return {"claims": claims}

    @app.post("/api/claims/toggle")
    async def api_claims_toggle(
        request: Request,
        payload: dict[str, Any] = Body(...),
    ) -> dict[str, Any]:
        opp_id = str(payload.get("opportunity_id") or "").strip()
        if not opp_id:
            raise HTTPException(status_code=400, detail="Missing opportunity_id")
        identity = _resolve_user_identity(request, store)
        claimer = (
            identity["name"]
            if identity["source"] == "tailscale"
            else str(payload.get("user_name") or identity["name"]).strip()
        )
        res = store.toggle_claim(opp_id, claimer, ttl_seconds=900)
        claims_out = _enrich_claims(res["claims"], store)
        await ws_hub.broadcast({"type": "claims_updated", "claims": claims_out})
        return {
            "claimed": res["claimed"],
            "claim": _enrich_claims([res["claim"]], store)[0] if res["claim"] is not None else None,
            "claims": claims_out,
        }

    @app.get("/api/history")
    async def api_history(
        have: str = Query(..., min_length=1),
        want: str = Query(..., min_length=1),
        range_hours: int = Query(default=168, ge=1, le=720),
        league: str | None = Query(default=None),
    ) -> dict[str, Any]:
        cfg = store.get_config()
        eff_league = (league or cfg.league).strip() or "Standard"
        points = store.get_pair_history(
            eff_league, have, want, limit_hours=range_hours
        )
        return {"league": eff_league, "have": have, "want": want, "points": points}

    @app.get("/api/item")
    async def api_item(
        item: str = Query(..., min_length=1),
        source: str | None = Query(default=None),
    ) -> dict[str, Any]:
        cfg = store.get_config()
        eff_source = source if source in ("hybrid", "ggg", "poe2scout") else cfg.source
        history = store.get_recent_snapshots(cfg.league, limit_hours=72)
        snap = history[-1] if history and eff_source in ("hybrid", "ggg") else None
        if snap is None and provider is not None:
            snap = await asyncio.to_thread(provider.get_snapshot, eff_source, cfg.league)
        if snap is None:
            raise HTTPException(status_code=404, detail="No market data available")
        info = scanner.inspect_item(snap, history, item, cfg)
        if not info:
            raise HTTPException(status_code=404, detail="Item not found")
        return info

    return app
