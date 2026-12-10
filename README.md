<p align="center"><img src="assets/icon.jpg" width="128" alt="Hideout Warrior" /></p>

# Hideout Warrior

A lightweight, read-only **Path of Exile 2 Currency Exchange** toolkit combining:
1. **Desktop Profit Overlay (`HideoutWarrior.exe`)** — Reads live order book ratios via OCR and estimates spread profit in **Exalted Orbs** and **Divine Orbs**.
2. **Discord Market Scanner & Alert Bot** — Aggregates GGG's official hourly Currency Exchange data and `poe2scout` across all currency categories, applies liquidity/persistence/winrate filters, and notifies Discord.

---

## Part 1: Desktop OCR Overlay (`HideoutWarrior.exe`)

### Features
- **Screen-Region Calibration:** Works on any resolution, monitor, or windowed layout by letting you select your own capture regions.
- **Automatic Currency Detection:** Reads both **I WANT** and **I HAVE** labels so quotes in Exalted Orbs, Divine Orbs, Chaos Orbs, or other currencies are automatically converted into Exalt and Divine profit estimates.
- **Live Reference Rates:** Fetches current league exchange rates from **poe2scout**, with optional manual rate overrides.
- **Low-Overhead Capture:** Captures only your calibrated UI regions and only scans while `Alt` is held (or continuously if preferred).
- **Order Book Depth at a Glance:** Displays top-tier Bid/Ask prices, Spread ROI %, projected profit per unit and per budget, and a Demand vs. Supply ratio bar.

### Download & Setup
1. Download `HideoutWarrior.exe` from the [Releases](../../releases) page (tagged release or rolling `latest` build) and run it.
2. Open the **Currency Exchange** in Path of Exile 2, hover over **Market Ratio**, and hold `Alt`.
3. Click **Guided Setup (Market Ratio -> I WANT -> I HAVE)** and drag boxes around the Market Ratio tooltip, **I WANT**, and **I HAVE** regions.
4. Select your **League**, set your **Budget**, and click **Start Overlay**.

Settings and calibrated coordinates are saved to `config.json` next to `HideoutWarrior.exe`.

---

## Part 2: Discord Market Scanner & Bot (PC Service)

### Features
- **Multi-Source Compatible (`hybrid`, `ggg`, `poe2scout`):** Combines GGG's official hourly PoE 2 exchange digests with `poe2scout` categories (`currency`, `omens`, `essences`, `catalysts`, `fragments`, etc.) and intra-hour drift checks.
- **Validated Promising Flips:** Filters opportunities using bottleneck volume clamping, Conservative (VWAP) vs. Passive Limit (Spread) modes, multi-hour persistence (`3/4 hrs`), and an automated **Trend Winrate %**.
- **Quiet Hours:** Stays silent when no flips clear your ROI and persistence gates.
- **Live `/config`:** Adjust budget, league, source, minimum ROI, and alert channel directly in Discord without restarting.

### Setup on Windows PC (Native Python — ~150 MB)
1. Install **Python 3.11+** (with *Add to PATH*).
2. Copy `.env.example` to `.env` and fill in `DISCORD_BOT_TOKEN` (and optionally `DISCORD_GUILD_ID`).
3. Double-click `run_bot.bat` (creates `.venv-bot`, installs `requirements-bot.txt`, and auto-restarts on crash).
4. *(Optional)* Run `.\register_autostart.ps1` in PowerShell to auto-start the bot at Windows logon (`.\register_autostart.ps1 -Unregister` removes it).

### Setup with Docker
```bash
cp .env.example .env
docker compose up -d --build
```

### Discord Slash Commands
- `/top [source] [mode] [steps] [budget]` — Ranked promising flips by estimated Deployable Net Profit (Div/Ex).
- `/check <item> [source]` — Full item breakdown across Exalt, Chaos, and Divine quotes, 24h trend, volume, and Trend Winrate %.
- `/compare <item> [source]` — Side-by-side Exalt vs. Chaos vs. Divine implied pricing.
- `/arb <currency> [steps] [budget] [source]` — Bounded simple-cycle arbitrage search starting from a currency you hold.
- `/watch <item> [min_roi]` / `/unwatch <item>` — Manage per-server watched item alerts.
- `/config [...]` — View or update live budget, league, default source, min ROI %, persistence gate, max hops, and alert channel.
- `/status` — Show latest stored GGG hourly digest timestamp and live anchor rates.

---

## Notes
Hideout Warrior uses read-only screen capture and public market APIs only. It does not read game memory or automate any inputs.
