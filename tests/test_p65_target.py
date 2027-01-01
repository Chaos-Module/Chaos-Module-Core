"""Exact-target gates independent of the private firmware files."""
from pathlib import Path
import subprocess
import tempfile
import tomllib
import unittest

import build

TARGET = "p65-3.100.031"


class P65Target(unittest.TestCase):
    def test_stock_procfs_receives_short_stable_distinct_names(self):
        from unittest.mock import patch
        ids = ["keyboard", "application_management", "resource_monitor"]
        names = build.cube_resident_names(TARGET, ids)
        self.assertEqual(names, build.cube_resident_names(TARGET, reversed(ids)))
        for name in names.values():
            self.assertRegex(name, "^c[0-9a-f]{7}$")
            row = f"{name},0x3d457fc5,0,0,0,0x3d43e0e8,999999,0x3d467c10,999999\n"
            self.assertLess(len(row), 64)
        self.assertEqual(build.cube_resident_names("p67-3.101.043", ids)["keyboard"],
                         "chaos.cube.keyboard")
        with patch.object(build.hashlib, "sha256") as digest:
            digest.return_value.hexdigest.return_value = "0" * 64
            with self.assertRaisesRegex(ValueError, "collision"):
                build.cube_resident_names(TARGET, ids)

    def test_standard_target_keeps_exact_identity_and_explicit_entry(self):
        self.assertIn(TARGET, build.discover_targets())
        self.assertNotIn(TARGET, build.discover_targets(pending=True))
        device, profile, symbols = build.load_target_config(TARGET)
        self.assertEqual(profile["loader"]["constructor_discovery"], "elf_entry")
        self.assertEqual(device["device_id"], "p65")
        self.assertTrue(profile["boot_identity"]["match_build"])
        self.assertEqual(profile["installer"]["watchface_id"], "979820260926")
        self.assertNotEqual(profile["installer"]["watchface_id"], profile["installer"]["preview"]["watchface_id"])
        self.assertIn("nuttx_insmod", {row["name"] for row in symbols})
        self.assertEqual(build.direct_asset_directory("p65", "3.100.031"),
                         "/data/app/watchface/market/979820260926/_lua/_Lua")
        self.assertEqual(build.direct_asset_directory("p65", "3.100.031", legacy=True),
                         "/data/app/watchface/market/990000000065/_lua/_Lua")
        self.assertIsNone(build.direct_asset_directory("p65", "3.100.032"))

    def test_manual_core_requires_an_exclusive_target_and_exact_ota(self):
        from contextlib import redirect_stderr
        from io import StringIO
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as tmp, patch.object(build, "prepare_target_assets") as assets:
            ota = Path(tmp) / "wrong.bin"
            ota.write_bytes(b"wrong full OTA")
            target = ["--target", TARGET]
            for args, error in [
                (["--all"], "requires --target only"),
                (target + ["--core"], "requires --target only"),
                (target + ["--ui-baseline", str(ota)], "requires --target only"),
                (target + ["--approve-cube", "all"], "requires --target only"),
                (["--target", "p67-3.101.043"], "No manual ET_REL adapter"),
                (target, "Wrong full OTA"),
            ]:
                stderr = StringIO()
                with self.subTest(args=args), redirect_stderr(stderr), patch(
                    "sys.argv", ["build.py", *args, "--manual-core", str(ota)]
                ):
                    with self.assertRaises(SystemExit) as failure:
                        build.main()
                    self.assertEqual(failure.exception.code, 2)
                    self.assertIn(error, stderr.getvalue())
            assets.assert_not_called()

    def test_core_compares_both_lines_and_keeps_property_strings_terminated(self):
        device = tomllib.loads((build.DEVICES_DIR / "p65/device.toml").read_text())
        fw = tomllib.loads((build.FIRMWARES_DIR / TARGET / "profile.toml").read_text())
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            build.generate_identity(device, fw, root / "generated_identity.rs")
            (root / "identity.rs").write_bytes((build.ROOT / "core/src/platform/identity.rs").read_bytes())
            (root / "probe.rs").write_text("""
mod generated_identity;
mod identity;
use generated_identity::*;
fn main() {
    assert_eq!(FIRMWARE_VERSION, b"3.100.031\\0");
    assert_eq!(FIRMWARE_BUILD, b"5265391:nx_best1502p_ap\\0");
    let read = |a: usize| {
        if a >= BOOT_BUILD_ADDRESS { b"5265391:nx_best1502p_ap\\n"[a-BOOT_BUILD_ADDRESS] }
        else { b"3.100.031\\n"[a-BOOT_VERSION_ADDRESS] }
    };
    assert!(identity::matches_boot_identity(read));
    for (base, bytes) in [(BOOT_VERSION_ADDRESS, FIRMWARE_VERSION), (BOOT_BUILD_ADDRESS, FIRMWARE_BUILD)] {
        for offset in 0..bytes.len() {
            assert!(!identity::matches_boot_identity(|a| if a == base + offset { 0 } else { read(a) }));
        }
    }
}
""")
            subprocess.run(["rustc", "--edition=2021", "-Awarnings", "probe.rs"], cwd=root, check=True)
            subprocess.run([root / "probe"], check=True)
            fw["boot_identity"]["readable_end"] = fw["boot_identity"]["build_address"] + len(fw["firmware_build"])
            with self.assertRaisesRegex(ValueError, "identity cell"):
                build.generate_identity(device, fw, root / "invalid.rs")

    def test_wide_assets_preserve_edges_and_text(self):
        from toolchain.imagegen import decode_for_verify
        from toolchain.assets import transparent_home_header, without_autostart_row
        with tempfile.TemporaryDirectory() as tmp:
            out = build.prepare_target_assets(TARGET, "lvgl9", "p65", dist=Path(tmp))
            self.assertFalse((out / "loader_autostart.bin").exists())
            for name in build.loader_resources("p65") + ["home_header.bin", "scrolling_header.bin"]:
                original, w, h = decode_for_verify((build.ASSET_SRC / name).read_bytes())
                if name == "home_header.bin":
                    original = transparent_home_header(original, w, h)
                if name == "loader_settings.bin":
                    original, w, h = without_autostart_row(original, w, h)
                pixels, width, height = decode_for_verify((out / name).read_bytes())
                if name == "scrolling_header.bin":
                    self.assertEqual((width, height), (432, 114))
                    alpha = pixels[3::4]
                    curve = original[3::4*w]
                    self.assertEqual(alpha, b"".join(bytes([a]) * width for a in b"\xff"*12 + curve))
                    self.assertGreater(alpha[65*width], 192)
                    self.assertLess(alpha[-1], 3)
                    continue
                self.assertEqual((width, height), (432, 514 if name.startswith("loader_") else h))
                for y in range(h):
                    before = original[y*w*4:(y+1)*w*4]
                    after = pixels[y*width*4:(y+1)*width*4]
                    if name == "loader_settings.bin" and 89 <= y < 250:
                        self.assertEqual(after[:240*4], before[:240*4])
                        self.assertEqual(after[-48*4:], before[-48*4:])
                    if name == "home_header.bin":
                        self.assertEqual(after[:80*4], before[:80*4])
                        self.assertEqual(after[-80*4:], before[-80*4:])
                    if name == "loader_main.bin" and 222 <= y <= 255:
                        self.assertEqual(after[:316*4], before[:316*4])
                    if name == "loader_main.bin" and 420 <= y <= 456:
                        self.assertEqual(after[72*4:360*4], before[24*4:312*4])

    def test_wrong_ota_is_rejected_before_rendering(self):
        from unittest.mock import Mock
        from toolchain.installer_preview import build_preview

        with tempfile.TemporaryDirectory() as tmp:
            ota = Path(tmp) / "wrong.bin"
            ota.write_bytes(b"not the registered full OTA")
            render, assets = Mock(), Mock()
            with self.assertRaisesRegex(ValueError, "Wrong full OTA"):
                build_preview(build.ROOT, TARGET, ota, render, assets)
            render.assert_not_called()
            assets.assert_not_called()
