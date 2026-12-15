# Hideout Warrior v1.0.0

Single-binary Path of Exile 2 Currency Exchange companion powered by Tauri v2, Rust (Axum + SQLite WAL + embedded ONNX PP-OCRv4), and React 19 + Tailwind CSS v4.

## Architecture

- **Frontend (`src/`)**: React 19 + TypeScript + Vite 6 + Tailwind CSS v4 (Obsidian & Gold theme) + transparent click-through HUD overlay (`overlay.html`).
- **Backend (`src-tauri/`)**: Single native Windows executable (`hideout-warrior.exe`) embedding the Axum API server, SQLite WAL ledger/market store, Win32 GDI screen capture, ONNX PP-OCRv4 engine (`embed-models`), DPAPI credential encryption, and Discord Market Board updater.
- **Fixtures (`tests/fixtures/`)**: Real PoE 2 Currency Exchange screenshots (`CE1.png`–`CE5.png`, `ratio.png`) for automated vision and ledger tests.

## Development

```bash
npm install
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
```

Previous v0 Python + dual-client architecture is archived on branch `v0-legacy`.
