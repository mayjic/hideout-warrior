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
if not errorlevel 1 goto :run_bot

echo Installing Hideout Warrior Bot dependencies...
where uv >nul 2>&1
if not errorlevel 1 (
    uv pip install --python "%VENV_PYTHON%" -r requirements-bot.txt
    if not errorlevel 1 goto :run_bot
)

"%VENV_PYTHON%" -m pip install --upgrade pip
if errorlevel 1 goto :install_failed
"%VENV_PYTHON%" -m pip install -r requirements-bot.txt
if not errorlevel 1 goto :run_bot

:install_failed
echo ERROR: Failed to install dependencies from requirements-bot.txt.
timeout /t 15
exit /b 1

:run_bot
set "PYTHONPATH=%CD%\src"

if "%~1"=="--self-test" (
    "%VENV_PYTHON%" -m hideout_warrior.bot --self-test
    exit /b %ERRORLEVEL%
)

:loop
echo Starting Hideout Warrior Discord Bot...
"%VENV_PYTHON%" -m hideout_warrior.bot %*
echo Bot exited with code %ERRORLEVEL%. Restarting in 5 seconds...
timeout /t 5 /nobreak >nul
goto loop
