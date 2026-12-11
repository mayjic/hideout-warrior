@echo off
setlocal
cd /d "%~dp0"

set "VENV_DIR=.venv-ocr"
set "VENV_PYTHON=%VENV_DIR%\Scripts\python.exe"

if exist "%VENV_PYTHON%" goto :check_deps

echo Creating Python virtual environment for Hideout Warrior OCR...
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
"%VENV_PYTHON%" -c "import PyQt6, mss, numpy, cv2, rapidocr_onnxruntime, requests" >nul 2>&1
if not errorlevel 1 goto :run_ocr

echo Installing Hideout Warrior OCR dependencies...
where uv >nul 2>&1
if not errorlevel 1 (
    uv pip install --python "%VENV_PYTHON%" -r requirements.txt
    if not errorlevel 1 goto :run_ocr
)

"%VENV_PYTHON%" -m pip install --upgrade pip
if errorlevel 1 goto :install_failed
"%VENV_PYTHON%" -m pip install -r requirements.txt
if not errorlevel 1 goto :run_ocr

:install_failed
echo ERROR: Failed to install dependencies from requirements.txt.
timeout /t 15
exit /b 1

:run_ocr
set "PYTHONPATH=%CD%\src"

if "%~1"=="--self-test" (
    "%VENV_PYTHON%" -m hideout_warrior.main --self-test
    exit /b %ERRORLEVEL%
)

if "%~1"=="--version" (
    "%VENV_PYTHON%" -m hideout_warrior.main --version
    exit /b %ERRORLEVEL%
)

echo Starting Hideout Warrior OCR Overlay...
"%VENV_PYTHON%" -m hideout_warrior.main %*
if errorlevel 1 (
    echo Hideout Warrior OCR exited with code %ERRORLEVEL%.
    timeout /t 10
    exit /b %ERRORLEVEL%
)
