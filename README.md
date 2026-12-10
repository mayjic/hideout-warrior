# Hideout Warrior

A lightweight, read-only **Path of Exile 2 Currency Exchange** overlay that reads live order book ratios via OCR and estimates spread profit in **Exalted Orbs** and **Divine Orbs**.

## Features
- **Screen-Region Calibration:** Works on any resolution, monitor, or windowed layout by letting you select your own capture regions.
- **Automatic Currency Detection:** Reads both **I WANT** and **I HAVE** labels so quotes in Exalted Orbs, Divine Orbs, Chaos Orbs, or other currencies are automatically converted into Exalt and Divine profit estimates.
- **Live Reference Rates:** Fetches current league exchange rates from **poe2scout**, with optional manual rate overrides.
- **Low-Overhead Capture:** Captures only your calibrated UI regions and only scans while `Alt` is held (or continuously if preferred).
- **Order Book Depth at a Glance:** Displays top-tier Bid/Ask prices, Spread ROI %, projected profit per unit and per budget, and a Demand vs. Supply ratio bar.

## Download & Run
1. Download `HideoutWarrior.exe` from the [Releases](../../releases) page (choose a tagged release or the rolling `latest` build).
2. Run `HideoutWarrior.exe` — no Python installation or extra setup is required.

## Setup & Calibration
1. Launch **Hideout Warrior** and open the **Currency Exchange** in Path of Exile 2.
2. Select any currency pair, hover over **Market Ratio**, and hold `Alt` so the **Available Trades / Competing Trades** tooltip is visible.
3. Click **Guided Setup (Market Ratio -> I WANT -> I HAVE)** and drag boxes around:
   - **Market Ratio tooltip** (the `Available Trades` & `Competing Trades` table)
   - **I WANT** currency name box
   - **I HAVE** currency name box *(optional — if skipped, the Fallback Quote dropdown is used)*
4. Select your **League**, set your **Budget** (e.g., `100 exalt` or `5 divine`), and click **Start Overlay**.

## Reading the Overlay
- **Header:** Shows the detected `I WANT / I HAVE` pair, active quote currency badge, and scan status (`HOLD ALT`, `LIVE`, or `NO READ`).
- **Bid (Buy) / Ask (Sell) / Spread ROI:** Top non-tail competing bid, top non-tail available ask, and percentage spread between them.
- **Per 1 Unit & Budget Profit:** Estimated profit per single unit and scaled to your configured budget, converted to **Ex** and **Div** (plus the native quote currency when applicable).
- **Demand vs. Supply Bar:** Compares top-tier Competing stock (demand) against Available stock (supply).
- **Order Book Preview:** Shows the top 3 parsed Available (`A`) and Competing (`C`) tiers for quick verification.

## Configuration
Settings and calibrated coordinates are saved automatically to `config.json` next to `HideoutWarrior.exe`:
- **Scan Trigger:** `Hold Alt` (default, scans only while `Alt` is pressed) or `Continuous`.
- **Manual Overrides:** Optional custom Divine or Chaos rates in Exalts if you want to override live `poe2scout` data.
- **Test on Image:** Run OCR and profit calculation on any saved screenshot without launching the game.

## Notes
Hideout Warrior uses read-only screen capture and OCR only. It does not read game memory or automate any inputs.
