@echo off
setlocal
cd /d "%~dp0"

if not exist ".venv-bot\Scripts\python.exe" (
    echo Creating Python virtual environment for Hideout Warrior Bot...
    python -m venv .venv-bot
    ".venv-bot\Scripts\python.exe" -m pip install --upgrade pip
    ".venv-bot\Scripts\pip.exe" install -r requirements-bot.txt
)

set PYTHONPATH=%CD%\src

:loop
echo Starting Hideout Warrior Discord Bot...
".venv-bot\Scripts\python.exe" -m hideout_warrior.bot
echo Bot exited with code %ERRORLEVEL%. Restarting in 5 seconds...
timeout /t 5 /nobreak >nul
goto loop
