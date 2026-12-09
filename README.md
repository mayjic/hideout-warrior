# Hideout Warrior

A lightweight, ToS-safe **Path of Exile 2 Currency Exchange OCR visualizer** with a gilded PoE-inspired HUD.

## Features
- **1-Box Dynamic Calibration:** Drag a box once over your `Alt` Market Ratio tooltip — works on any resolution or window position (saved to `config.json`).
- **Fast Region-Only Capture:** Captures only your calibrated tooltip box while `Alt` is held (or continuously).
- **Exalt & Divine Profit Projection:** Converts projected spread profit into both **Exalted Orbs** and **Divine Orbs** using live **poe2scout** rates (no API key required) or a manual rate override.
- **Supply vs. Demand Bar:** Shows top-tier Competing (demand) vs. Available (supply) stock at a glance.
- **GitHub Actions CI/CD:** Automatically runs `pytest` (including real PoE 2 tooltip OCR) and builds `HideoutWarrior.exe` on `windows-latest`.

## Getting the `.exe`
1. Push this repository to GitHub (`main` branch).
2. Open the **Actions** tab on GitHub and click the latest **Test and Build HideoutWarrior.exe** run.
3. Download **HideoutWarrior-windows-exe** from the **Artifacts** section.

## Quick Usage
1. Launch `HideoutWarrior.exe`.
2. Open PoE 2's Currency Exchange (Alva), hover **Market Ratio**, and hold `Alt`.
3. Click **Calibrate Alt Box** in Hideout Warrior and drag a box around the `Available Trades` / `Competing Trades` tooltip.
4. Choose your **I Have** quote currency (`exalt` or `divine`), set your **Budget**, and click **Start Overlay**.
