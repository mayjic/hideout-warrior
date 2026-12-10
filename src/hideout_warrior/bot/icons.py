"""Icon cache and automated Discord Application Emoji synchronization."""

from __future__ import annotations

import asyncio
import io
import logging
import re
from pathlib import Path
from typing import TYPE_CHECKING

import requests
from PIL import Image

from hideout_warrior import __version__

if TYPE_CHECKING:
    import discord
    from hideout_warrior.market.store import MarketStore

log = logging.getLogger("hideout_warrior.icons")

_SAFE_FILE_RE = re.compile(r"[^a-z0-9_-]+")
_SAFE_EMOJI_RE = re.compile(r"[^a-z0-9_]+")

PRIORITY_KEYS = (
    "divine orb",
    "exalted orb",
    "chaos orb",
    "mirror of kalandra",
    "orb of annulment",
    "greater exalted orb",
    "perfect exalted orb",
    "greater chaos orb",
    "perfect chaos orb",
    "vaal orb",
)


def sanitize_filename(key: str) -> str:
    slug = _SAFE_FILE_RE.sub("_", key.strip().lower()).strip("_")
    return slug[:64] or "item"


def sanitize_emoji_name(key: str) -> str:
    tail = key.strip().lower().split("/")[-1]
    body = _SAFE_EMOJI_RE.sub("_", tail).strip("_")
    name = f"poe2_{body}" if not body.startswith("poe2_") else body
    return name[:32] if len(name) >= 2 else "poe2_orb"


class IconManager:
    """Downloads, caches 64x64 PoE 2 PNG icons, and syncs Discord Application Emojis."""

    def __init__(
        self,
        icons_dir: Path | str = Path("data/icons"),
        timeout: float = 8.0,
    ) -> None:
        self.icons_dir = Path(icons_dir)
        self.icons_dir.mkdir(parents=True, exist_ok=True)
        self.timeout = timeout
        self._headers = {
            "User-Agent": (
                f"HideoutWarrior/{__version__} "
                "(https://github.com/mayjic/hideout-warrior)"
            ),
        }

    def icon_filename(self, item_key: str) -> str:
        return f"{sanitize_filename(item_key)}.png"

    def get_cached_path(self, item_key: str) -> Path | None:
        path = self.icons_dir / self.icon_filename(item_key)
        return path if path.exists() else None

    def get_icon_path(self, item_key: str, icon_url: str | None) -> Path | None:
        """Return local 64x64 PNG path, downloading and caching if needed."""
        path = self.icons_dir / self.icon_filename(item_key)
        if path.exists():
            return path
        if not icon_url:
            return None

        try:
            resp = requests.get(icon_url, headers=self._headers, timeout=self.timeout)
            resp.raise_for_status()
            img = Image.open(io.BytesIO(resp.content)).convert("RGBA")
            img = img.resize((64, 64), Image.Resampling.LANCZOS)
            img.save(path, format="PNG")
            return path
        except Exception as exc:
            log.debug("Failed to cache icon for %s: %s", item_key, exc)
            return None

    def prefetch_icons(
        self, icon_map: dict[str, str], max_count: int = 60
    ) -> dict[str, Path]:
        """Download and cache icons for priority + top items synchronously."""
        ordered_keys = self._prioritize_keys(icon_map)
        cached: dict[str, Path] = {}
        seen_urls: set[str] = set()

        for key in ordered_keys:
            if len(cached) >= max_count:
                break
            url = icon_map.get(key)
            if not url or url in seen_urls:
                continue
            path = self.get_icon_path(key, url)
            if path is not None:
                cached[key] = path
                seen_urls.add(url)
        return cached

    @staticmethod
    def _prioritize_keys(icon_map: dict[str, str]) -> list[str]:
        keys: list[str] = []
        for p in PRIORITY_KEYS:
            if p in icon_map:
                keys.append(p)
        for k in icon_map:
            if "/" not in k and "-" not in k and k not in keys:
                keys.append(k)
        for k in icon_map:
            if k not in keys:
                keys.append(k)
        return keys

    async def sync_application_emojis(
        self,
        bot: "discord.Client",
        store: "MarketStore",
        icon_map: dict[str, str],
        max_count: int = 40,
    ) -> int:
        """Upload missing PoE 2 icons as Discord Application Emojis and save to SQLite."""
        try:
            existing = await bot.fetch_application_emojis()
        except Exception as exc:
            log.warning("Could not fetch application emojis: %s", exc)
            return 0

        existing_by_name = {e.name: str(e) for e in existing}
        synced = 0
        seen_urls: set[str] = set()

        for key in self._prioritize_keys(icon_map):
            if synced >= max_count:
                break
            url = icon_map.get(key)
            if not url or url in seen_urls:
                continue
            seen_urls.add(url)

            emoji_name = sanitize_emoji_name(key)
            if emoji_name in existing_by_name:
                store.save_emoji(key, existing_by_name[emoji_name], emoji_name)
                synced += 1
                continue

            path = await asyncio.to_thread(self.get_icon_path, key, url)
            if path is None or not path.exists():
                continue

            try:
                png_bytes = path.read_bytes()
                created = await bot.create_application_emoji(
                    name=emoji_name, image=png_bytes
                )
                markup = str(created)
                existing_by_name[emoji_name] = markup
                store.save_emoji(key, markup, emoji_name)
                synced += 1
                await asyncio.sleep(0.8)
            except Exception as exc:
                log.warning("Failed creating app emoji %s: %s", emoji_name, exc)
                continue

        return synced
