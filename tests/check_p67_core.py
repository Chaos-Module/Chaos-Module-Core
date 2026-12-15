"""Type-check the complete Cube host for one exact P67 AP without linking a KO."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile
from unittest.mock import patch

from p67_v4_firmware import inputs
from run_p67_stock_module_checks import identify_p67, P67_V4, ROOT
import build


def check(ap):
    target = identify_p67(ap)
    device, profile, symbols = inputs(ap) if target == P67_V4 else build.load_target_config(target)
    assert profile["target_id"] == target and profile["ap_size_bytes"] == len(ap)
    assert device["device_id"] == profile["device_id"] == "p67"
    assert profile["ui_abi"] == "lvgl9" and profile["module_abi"] == 1
    with tempfile.TemporaryDirectory(prefix="p67-host-check-") as tmp:
        work = Path(tmp)
        build.generate_bindings(symbols, target, work / "symbols.rs")
        build.generate_identity(device, profile, work / "identity.rs")
        # Use a separate, empty intake catalog. Never replace the real catalog
        # or publish a package for a pending target.
        with patch.object(build, "BUILD_DIR", work):
            approvals, plan, assets = build.prepare_cube_intake(profile, work, [])
        assert not plan["packages"] and not assets
        env = dict(os.environ, CARGO_TARGET_DIR=str(work / "cargo"),
                   CHAOS_BINDINGS_DIR=str(work), CHAOS_CUBE_APPROVALS=str(approvals),
                   CHAOS_NATIVE_LAYOUT=profile.get("native_layout", "standard"),
                   CHAOS_UI_ABI=profile["ui_abi"], CHAOS_ASSET_DIR="/data/chaos/assets/test")
        subprocess.run(["cargo", "check", "--locked", "--offline", "-p", "chaos_core",
                        "--target", "thumbv8m.main-none-eabi", "--features", "cube-intake",
                        "--release"], env=env, cwd=ROOT, check=True)
    print(f"{target}: Core type-check passed with {len(symbols)} bindings and no approved packages")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without Python optimization to keep verification assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    check(parser.parse_args().ap.read_bytes())
