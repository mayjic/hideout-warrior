"""FastAPI gilded Web GUI server for private Tailscale market analytics."""

from __future__ import annotations

import asyncio
from dataclasses import asdict
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from fastapi import FastAPI, HTTPException, Query
from fastapi.responses import FileResponse, HTMLResponse

from hideout_warrior import __version__
from hideout_warrior.bot.icons import IconManager
from hideout_warrior.market.hybrid_provider import HybridProvider
from hideout_warrior.market.scanner import MarketScanner
from hideout_warrior.market.store import MarketStore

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


def create_web_app(
    store: MarketStore,
    provider: HybridProvider | None,
    scanner: MarketScanner,
    icon_manager: IconManager,
) -> FastAPI:
    """Create the FastAPI application serving the gilded Market Desk Web GUI."""
    app = FastAPI(title="Hideout Warrior Market Desk", version=__version__)

    @app.get("/", response_class=HTMLResponse)
    async def index() -> str:
        return _DASHBOARD_HTML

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
        steps: int | None = Query(default=None, ge=2, le=5),
        budget: float | None = Query(default=None, gt=0),
        q: str = Query(default=""),
        refresh: bool = Query(default=False),
    ) -> dict[str, Any]:
        cfg = store.get_config()
        eff_source = source if source in ("hybrid", "ggg", "poe2scout") else cfg.source
        eff_budget = budget if budget is not None else cfg.budget_div
        history = store.get_recent_snapshots(cfg.league, limit_hours=72)

        snap = None
        if not refresh and history and eff_source in ("hybrid", "ggg"):
            snap = history[-1]
            # Attach live icons if available in cache
            if provider is not None and not snap.item_icons:
                try:
                    snap.item_icons = await asyncio.to_thread(
                        provider.scout.build_icon_map, cfg.league
                    )
                except Exception:
                    pass
        elif provider is not None:
            snap = await asyncio.to_thread(provider.get_snapshot, eff_source, cfg.league)
            if eff_source in ("hybrid", "ggg") and snap.pairs:
                store.save_snapshot(snap)
                history = store.get_recent_snapshots(cfg.league, limit_hours=72)

        if snap is None:
            return {
                "league": cfg.league,
                "source": eff_source,
                "budget_div": eff_budget,
                "updated_utc": "No snapshots yet",
                "highlights": {
                    "divine_to_exalt": 100.0,
                    "chaos_to_exalt": 4.0,
                    "hottest_liquidity": [],
                    "dumping_watch": [],
                },
                "opportunities": [],
            }

        prior = [h for h in history if h.timestamp < snap.timestamp]
        opps = scanner.find_top_opportunities(
            snapshot=snap,
            history_snapshots=prior,
            cfg=cfg,
            mode=mode,
            max_steps=steps,
            budget_div=eff_budget,
            strict_alert_gates=False,
            limit=40,
        )
        if q.strip():
            needle = q.strip().lower()
            opps = [
                o
                for o in opps
                if any(needle in part.lower() for part in o.path)
            ]

        highlights = scanner.compute_market_highlights(snap, prior)
        serialized: list[dict[str, Any]] = []
        for opp in opps:
            row = asdict(opp)
            key = opp.primary_item_key or (opp.path[1] if len(opp.path) > 1 else opp.path[0])
            cached = icon_manager.get_cached_path(key)
            if cached is not None:
                row["icon_src"] = f"/icons/{cached.name}"
            else:
                row["icon_src"] = opp.primary_icon_url
            serialized.append(row)

        updated_utc = datetime.fromtimestamp(snap.timestamp, tz=timezone.utc).strftime(
            "%Y-%m-%d %H:%M UTC"
        )
        return {
            "league": cfg.league,
            "source": eff_source,
            "budget_div": eff_budget,
            "updated_utc": updated_utc,
            "highlights": highlights,
            "opportunities": serialized,
        }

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
