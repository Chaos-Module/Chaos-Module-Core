#!/usr/bin/env python3
"""Watchface installer packager for Chaos."""

import json
import zipfile
from pathlib import Path


def build_installer_package(
    target_id: str,
    fw_profile: dict,
    loader_path: Path,
    ko_path: Path,
    out_path: Path,
) -> None:
    manifest = {
        "schema": 1,
        "name": "Chaos",
        "target_id": target_id,
        "device_id": fw_profile["device_id"],
        "firmware_version": fw_profile["firmware_version"],
        "entry_lua": "loader.lua",
        "core_ko": "chaos_core.ko",
    }

    out_path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(out_path, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("manifest.json", json.dumps(manifest, indent=2) + "\n")
        zf.write(loader_path, "loader.lua")
        zf.write(ko_path, "chaos_core.ko")
