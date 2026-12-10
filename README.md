<p align="center"><img src="assets/icon.jpg" width="128" alt="Hideout Warrior" /></p>

# Hideout Warrior

A lightweight, read-only **Path of Exile 2 Currency Exchange** toolkit combining:
1. **Desktop Profit Overlay (`HideoutWarrior.exe`)** — Reads live order book ratios via OCR and estimates spread profit in **Exalted Orbs** and **Divine Orbs**.
2. **Discord Live Market Board & Tailscale Web GUI** — Aggregates GGG's official hourly Currency Exchange data and `poe2scout` across all currency categories, renders a gilded PNG table board with real PoE 2 currency icons, updates a single `#flip-alerts` message hourly, and serves an interactive Web GUI.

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

## Part 2: Discord Live Market Board & Tailscale Web GUI

### Features
- **Single Live-Edited Board (`#flip-alerts`):** Edits one pinned-style message every hour at `:02 UTC` instead of spamming new posts—keeping your alert channel clean even with `Send Messages` disabled for regular users.
- **Gilded PNG Table + Real PoE 2 Icons:** Renders an aligned dark-obsidian & gold table card with real PoE 2 currency icons (`data/icons/`), Market Pulse, Hottest Liquidity, Dumping Watch, and Signal badges (`SURGE`, `SPIKE`, `DRYING`, `DUMP`, `PERSIST`).
- **Auto Icon & App Emoji Sync on Startup:** Downloads PoE 2 currency icons and automatically registers missing Discord Application Emojis (configurable via `SYNC_APP_EMOJIS=true` or `/sync_emojis`).
- **Interactive Ephemeral Buttons:** `Budget Calc`, `Check Item`, and `Arb Finder` buttons open popup modals and reply privately (`ephemeral`) without cluttering `#flip-alerts`.
- **Tailscale Web GUI:** Runs an embedded gilded FastAPI dashboard on `http://<tailscale-ip>:8080` (linked directly from the board's `Open Market Desk` button via `WEB_DASHBOARD_URL`).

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
- `/board` — Post or refresh the single live-edited board in your configured alert channel.
- `/top [source] [mode] [steps] [budget]` — Render a top promising flips PNG table on demand.
- `/check <item> [source]` — Full item breakdown across Exalt, Chaos, and Divine quotes, 24h trend, volume, and Trend Winrate %.
- `/compare <item> [source]` — Side-by-side Exalt vs. Chaos vs. Divine implied pricing.
- `/arb <currency> [steps] [budget] [source]` — Bounded simple-cycle arbitrage search starting from a currency you hold.
- `/watch <item> [min_roi]` / `/unwatch <item>` — Manage per-server watched item alerts.
- `/sync_emojis` — Manually sync PoE 2 currency icons to Discord Application Emojis.
- `/config [...]` — View or update live budget (`0` = General per-1-Div), league, source, min ROI %, persistence gate, max hops, alert channel, and `web_url`.
- `/status` — Show latest stored GGG hourly digest timestamp, live anchor rates, and synced emoji count.

---

## Notes
Hideout Warrior uses read-only screen capture and public market APIs only. It does not read game memory or automate any inputs.
