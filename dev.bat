@echo off
setlocal enabledelayedexpansion
cd /d "%~dp0"

echo ==================================================
echo   Hideout Warrior - Dev Mode (Rust + Vite HMR)
echo ==================================================

if not exist "node_modules" (
    echo [1/3] Installing npm dependencies...
    call npm install
    if errorlevel 1 (
        echo Failed to install npm dependencies.
        exit /b 1
    )
)

echo [2/3] Starting Rust headless backend on http://127.0.0.1:8765 ...
start "Hideout Warrior Backend (Rust :8765)" cmd /k "cargo run --manifest-path src-tauri\Cargo.toml -- --headless --port 8765"

echo [3/3] Starting Vite WebUI dev server on http://localhost:1420 ...
echo       API proxy -> http://127.0.0.1:8765/api
echo.
set HW_BACKEND_PORT=8765
call npm run dev
