# Hideout Warrior

A lightweight, ToS-safe **Path of Exile 2 Currency Exchange OCR visualizer** with a gilded PoE-inspired HUD.

## Features
- **3-Box Dynamic Calibration:** Drag boxes once over your `Alt` Market Ratio tooltip, `I WANT` label, and `I HAVE` label — works on any resolution or window position (saved to `config.json`).
- **Auto-Detected Quote Currency:** Reads `I HAVE` (`Exalted Orb`, `Divine Orb`, `Chaos Orb`, or any currency) and automatically converts projected spread profit into **Exalts** and **Divines** using live **poe2scout** rates (no API key required).
- **Fast Region-Only Capture:** Captures only your calibrated boxes while `Alt` is held (or continuously).
- **Supply vs. Demand Bar:** Shows top-tier Competing (demand) vs. Available (supply) stock at a glance.
- **GitHub Actions CI/CD:** Automatically runs `pytest` (including real PoE 2 tooltip & label OCR) and publishes `HideoutWarrior.exe` on `windows-latest`.

## Getting the `.exe`
1. Download `HideoutWarrior.exe` directly from the **Releases** page (tagged `v*` releases or the rolling `latest` prerelease).
2. Or check the **Actions** tab on GitHub for workflow artifacts.

## Quick Usage
1. Launch `HideoutWarrior.exe`.
2. Open PoE 2's Currency Exchange (Alva), hover **Market Ratio**, and hold `Alt`.
3. Click **Guided 3-Box Setup** and drag boxes around:
   - `Alt` Market Ratio tooltip
   - `I WANT` currency name
   - `I HAVE` currency name
4. Set your **Budget** and click **Start Overlay**.
