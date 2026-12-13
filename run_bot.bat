@echo off
setlocal
cd /d "%~dp0"

set "VENV_DIR=.venv-bot"
set "VENV_PYTHON=%VENV_DIR%\Scripts\python.exe"

if exist "%VENV_PYTHON%" goto :check_deps

echo Creating Python virtual environment for Hideout Warrior Bot...
py -3.11 -m venv "%VENV_DIR%" >nul 2>&1
if exist "%VENV_PYTHON%" goto :check_deps

py -3 -m venv "%VENV_DIR%" >nul 2>&1
if exist "%VENV_PYTHON%" goto :check_deps

where uv >nul 2>&1
if not errorlevel 1 (
    uv venv "%VENV_DIR%" --python 3.11 --seed >nul 2>&1
    if not exist "%VENV_PYTHON%" uv venv "%VENV_DIR%" --seed
)
if exist "%VENV_PYTHON%" goto :check_deps

python -m venv "%VENV_DIR%" >nul 2>&1
if exist "%VENV_PYTHON%" goto :check_deps

echo ERROR: Could not create virtual environment in "%VENV_DIR%".
echo Install Python 3.11+ from https://www.python.org/downloads/ with "Add Python to PATH".
timeout /t 15
exit /b 1

:check_deps
"%VENV_PYTHON%" -c "import discord, dotenv, requests, PIL, fastapi, uvicorn, websockets" >nul 2>&1
if not errorlevel 1 goto :build_web

echo Installing Hideout Warrior Bot dependencies...
where uv >nul 2>&1
if not errorlevel 1 (
    uv pip install --python "%VENV_PYTHON%" -r requirements-bot.txt
    if not errorlevel 1 goto :build_web
)

"%VENV_PYTHON%" -m pip install --upgrade pip
if errorlevel 1 goto :install_failed
"%VENV_PYTHON%" -m pip install -r requirements-bot.txt
if not errorlevel 1 goto :build_web

:install_failed
echo ERROR: Failed to install dependencies from requirements-bot.txt.
timeout /t 15
exit /b 1

:build_web
if "%~1"=="--self-test" goto :run_bot
if not exist "web\package.json" goto :run_bot

set "NEED_WEB_BUILD=0"
if /i "%~1"=="--rebuild-web" set "NEED_WEB_BUILD=1"
if not exist "web\dist\index.html" set "NEED_WEB_BUILD=1"

if "%NEED_WEB_BUILD%"=="0" (
    powershell -NoProfile -Command "$d=(Get-Item 'web\dist\index.html').LastWriteTimeUtc; $s=Get-ChildItem 'web\src','web\package.json','web\index.html' -Recurse -File -ErrorAction SilentlyContinue | Where-Object { $_.LastWriteTimeUtc -gt $d } | Select-Object -First 1; if ($s) { exit 1 } else { exit 0 }" >nul 2>&1
    if errorlevel 1 set "NEED_WEB_BUILD=1"
)

if "%NEED_WEB_BUILD%"=="0" goto :run_bot

where npm >nul 2>&1
if errorlevel 1 (
    echo WARNING: Node.js/npm not found; WebUI will use legacy fallback until built.
    goto :run_bot
)

echo Building Obsidian React WebUI ^(web\dist^)...
pushd web
if not exist "node_modules" (
    call npm ci
    if errorlevel 1 call npm install
    if errorlevel 1 (
        echo WARNING: Failed to install WebUI dependencies; WebUI will use legacy fallback.
        popd
        goto :run_bot
    )
)
call npm run build
if errorlevel 1 (
    echo WARNING: Failed to build WebUI; WebUI will use legacy fallback.
)
popd

:run_bot
set "PYTHONPATH=%CD%\src"
set "BOT_ARGS=%*"
if defined BOT_ARGS set "BOT_ARGS=%BOT_ARGS:--rebuild-web=%"

if "%~1"=="--self-test" (
    "%VENV_PYTHON%" -m hideout_warrior.bot --self-test
    exit /b %ERRORLEVEL%
)

:loop
echo Starting Hideout Warrior Discord Bot...
"%VENV_PYTHON%" -m hideout_warrior.bot %BOT_ARGS%
echo Bot exited with code %ERRORLEVEL%. Restarting in 5 seconds...
timeout /t 5 /nobreak >nul
goto loop
