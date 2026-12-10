<p align="center"><img src="assets/icon.jpg" width="128" alt="Hideout Warrior" /></p>

# Hideout Warrior

A lightweight, read-only **Path of Exile 2 Currency Exchange** toolkit combining:
1. **Desktop Profit Overlay (`HideoutWarrior.exe`)** — Reads live order book ratios via OCR, converts profit into **Exalted Orbs** and **Divine Orbs**, and displays a live **Trend Guard** (24h trend, Winrate %, hourly volume) right on your overlay.
2. **Dual Live-Edited Discord Boards & Tailscale Web GUI** — Separates **GGG Official Safe Limit Flips** (`lowest_stock > 0` two-sided books, 24h inline sparklines) from **`poe2scout` Intra-Hour VWAP Cycles & Div/Ex Market Pulse**, paired with an interactive gilded Web GUI.

---

## Part 1: Desktop OCR Overlay (`HideoutWarrior.exe`)

### Features
- **Screen-Region Calibration:** Works on any resolution, monitor, or windowed layout by letting you select your own capture regions.
- **Automatic Currency Detection:** Reads both **I WANT** and **I HAVE** labels so quotes in Exalted Orbs, Divine Orbs, Chaos Orbs, or other currencies are automatically converted into Exalt and Divine profit estimates.
- **Overlay Trend Guard:** Checks the scanned `I WANT` item against your optional Bot Web GUI URL (`Trend Server URL`) or directly against GGG/`poe2scout` to warn about falling-knife dumps and show 24h trend, Winrate %, and hourly liquidity.
- **Low-Overhead Capture:** Captures only your calibrated UI regions while `Alt` is held (or continuously).

### Download & Setup
1. Download `HideoutWarrior.exe` from the [Releases](../../releases) page (tagged release or rolling `latest` build) and run it.
2. Open the **Currency Exchange** in Path of Exile 2, hover over **Market Ratio**, and hold `Alt`.
3. Click **Guided Setup (Market Ratio -> I WANT -> I HAVE)** and drag boxes around the Market Ratio tooltip, **I WANT**, and **I HAVE** regions.
4. Select your **League**, set your **Budget** (and optional **Trend Server URL**), and click **Start Overlay**.

---

## Part 2: Discord Live Market Boards & Tailscale Web GUI

### Features
- **Two Compact Live-Edited Boards (`#flip-alerts`):**
  - **Board 1 — GGG Official Safe Flips:** Two-sided order books only (`lowest_stock > 0`), realistic Limit spread math, persistence (`X/4`), 24h inline sparklines, and health/signal pills (`SURGE`, `SPIKE`, `DRYING`, `PERSIST`).
  - **Board 2 — `poe2scout` Pulse & VWAP Cycles:** Intra-hour VWAP arbitrage cycles, `Divine : Exalt` trend chart, Hottest Liquidity, Falling Knives to Avoid, and persistent interactive modal buttons (`Budget Calc`, `Check Item`, `Arb Finder`, `Open Market Desk`).
- **Auto Icon & App Emoji Sync on Startup:** Downloads PoE 2 currency icons (`data/icons/`) and automatically registers missing Discord Application Emojis (`SYNC_APP_EMOJIS=true` or `/sync_emojis`).
- **Tailscale Web GUI:** Embedded gilded FastAPI dashboard on `http://<tailscale-ip>:8080`.

### Bot Permissions (Discord OAuth2)
* **Scopes:** `bot`, `applications.commands`
* **Bot Permissions:** `View Channels`, `Send Messages`, `Embed Links`, `Attach Files`, *(optional)* `Read Message History`
* **Privileged Gateway Intents:** All **OFF**
* **Read-Only `#flip-alerts` Setup:** Disable `Send Messages` for `@everyone` in `#flip-alerts` while keeping `View Channels` and `Read Message History` enabled—users can still click the interactive modal buttons.

### Setup on Windows PC (Native Python)
1. Install **Python 3.11+** (with *Add to PATH*).
2. Copy `.env.example` to `.env` and fill in `DISCORD_BOT_TOKEN`, optional `DISCORD_GUILD_ID`, and optional `WEB_DASHBOARD_URL=http://<your-tailscale-ip>:8080`.
3. Double-click `run_bot.bat` (creates `.venv-bot`, installs `requirements-bot.txt`, and auto-restarts on crash).
4. *(Optional)* Run `.\register_autostart.ps1` in PowerShell to auto-start at Windows logon (`.\register_autostart.ps1 -Unregister` removes it).

### Setup with Docker
```bash
cp .env.example .env
docker compose up -d --build
```

### Discord Slash Commands
- `/board` — Post or refresh both live-edited boards (GGG & `poe2scout`) in your configured alert channel.
- `/top [source] [mode] [steps] [budget]` — Render a top promising flips PNG table on demand.
- `/check <item> [source]` — Full item breakdown across Exalt, Chaos, and Divine quotes, 24h trend, volume, and Trend Winrate %.
- `/compare <item> [source]` — Side-by-side Exalt vs. Chaos vs. Divine implied pricing.
- `/arb <currency> [steps] [budget] [source]` — Bounded simple-cycle arbitrage search starting from a currency you hold.
- `/watch <item> [min_roi]` / `/unwatch <item>` — Manage per-server watched item alerts.
- `/sync_emojis` — Manually sync PoE 2 currency icons to Discord Application Emojis.
- `/config [...]` — View or update live budget (`0` = General per-1-Div), league, source, min ROI %, persistence gate, max hops, `rows` (`5–15`), alert channel, and `web_url`.
- `/status` — Show latest stored GGG hourly digest timestamp, live anchor rates, and synced emoji count.

---

## Notes
Hideout Warrior uses read-only screen capture and public market APIs only. It does not read game memory or automate any inputs.
