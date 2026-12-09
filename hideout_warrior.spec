# -*- mode: python ; coding: utf-8 -*-
"""PyInstaller spec for HideoutWarrior.exe (one-file windowed Windows build)."""

from PyInstaller.utils.hooks import collect_data_files

rapidocr_datas = collect_data_files("rapidocr_onnxruntime")

a = Analysis(
    ["src/hideout_warrior/main.py"],
    pathex=["src"],
    binaries=[],
    datas=rapidocr_datas,
    hiddenimports=[
        "rapidocr_onnxruntime",
        "onnxruntime",
        "cv2",
        "mss",
    ],
    hookspath=[],
    hooksconfig={},
    runtime_hooks=[],
    excludes=[],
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
