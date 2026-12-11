"""Optional client to push live OCR scans to a shared Tailscale server."""

from __future__ import annotations

import re
import time

import requests

from hideout_warrior.models import OrderBook
from hideout_warrior.parser import clean_currency_label


def _slug_id(name: str) -> str:
    cleaned = clean_currency_label(name).lower().replace("'", "")
    return re.sub(r"[^a-z0-9]+", "-", cleaned).strip("-")


def push_live_scan(
    server_url: str,
    league: str,
    want_name: str,
    have_name: str,
    book: OrderBook,
    token: str | None = None,
    timeout: float = 2.0,
) -> tuple[bool, str]:
    """POST live OCR available tiers to `{server_url}/api/ocr/push` without raising."""
    base = (server_url or "").strip().rstrip("/")
    if not base:
        return False, "No server URL"

    clean_want = clean_currency_label(want_name)
    clean_have = clean_currency_label(have_name)
    if not clean_want or not clean_have:
        return False, "Missing I WANT / I HAVE label"

    source_tiers = [t for t in book.available if not t.is_tail] or list(book.available)
    tiers = [
        {
            "have_amount": float(t.right),
            "want_amount": float(t.left),
            "stock_available": int(t.stock),
        }
        for t in source_tiers
        if t.left > 0 and t.right > 0
    ]
    if not tiers:
        return False, "No valid tiers to push"

    payload = {
        "league": (league or "Standard").strip(),
        "have_id": _slug_id(clean_have),
        "want_id": _slug_id(clean_want),
        "have_name": clean_have,
        "want_name": clean_want,
        "captured_at": int(time.time()),
        "tiers": tiers,
    }
    headers = {"Content-Type": "application/json"}
    if token and token.strip():
        headers["Authorization"] = f"Bearer {token.strip()}"

    try:
        resp = requests.post(
            f"{base}/api/ocr/push",
            json=payload,
            headers=headers,
            timeout=timeout,
        )
        if 200 <= resp.status_code < 300:
            try:
                body = resp.json()
                if isinstance(body, dict) and body.get("quarantined"):
                    reason = body.get("reason") or "outlier"
                    return False, f"Quarantined ({reason})"
            except Exception:
                pass
            return True, f"Pushed {len(tiers)} tiers ({resp.status_code})"
        return False, f"HTTP {resp.status_code}"
    except Exception as exc:
        return False, f"Push failed ({type(exc).__name__})"
