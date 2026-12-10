# -*- mode: python ; coding: utf-8 -*-
"""PyInstaller spec for HideoutWarrior.exe (one-file windowed Windows build)."""

import os
from PyInstaller.utils.hooks import collect_data_files

rapidocr_datas = collect_data_files("rapidocr_onnxruntime")
icon_file = "assets/icon.ico" if os.path.exists("assets/icon.ico") else "assets/icon.jpg"

a = Analysis(
    ["src/hideout_warrior/main.py"],
    pathex=["src"],
    binaries=[],
    datas=rapidocr_datas + [("assets/icon.jpg", "assets")],
    hiddenimports=[
        "rapidocr_onnxruntime",
        "onnxruntime",
        "cv2",
        "mss",
    ],
    hookspath=[],
    hooksconfig={},
    runtime_hooks=[],
    excludes=["discord", "hideout_warrior.bot", "hideout_warrior.web", "dotenv", "fastapi", "uvicorn", "starlette"],
    noarchive=False,
)

pyz = PYZ(a.pure)

exe = EXE(
    pyz,
    a.scripts,
    a.binaries,
    a.datas,
    [],
    name="HideoutWarrior",
    icon=icon_file,
    debug=False,
    bootloader_ignore_signals=False,
    strip=False,
    upx=True,
    upx_exclude=[],
    runtime_tmpdir=None,
    console=False,
    disable_windowed_traceback=False,
    argv_emulation=False,
    target_arch=None,
    codesign_identity=None,
    entitlements_file=None,
)
