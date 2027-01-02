"""Target selection must never silently bind N67 code to p67 addresses/ABI."""
import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
import build


class TargetIsolationTests(unittest.TestCase):
    def test_only_p67_ships_autostart_and_n67_settings_close_the_gap(self):
        from toolchain.imagegen import decode_for_verify
        source = build.ASSET_SRC / "loader_settings.bin"
        rgba, width, height = decode_for_verify(source.read_bytes())
        self.assertEqual((width, height), (336, 517))
        with tempfile.TemporaryDirectory() as directory, patch.object(build, "DIST_DIR", Path(directory)):
            p67 = build.prepare_target_assets("p67-3.101.043", "lvgl9", "p67")
            self.assertEqual((p67 / source.name).read_bytes(), source.read_bytes())
            self.assertTrue((p67 / "loader_autostart.bin").exists())
            old = Path(directory) / "n67-3.1.190/assets/loader_autostart.bin"
            old.parent.mkdir(parents=True)
            old.write_bytes(b"stale generated page")
            n67 = build.prepare_target_assets("n67-3.1.190", "lvgl8", "n67")
            self.assertFalse(old.exists())
            actual, w, h = decode_for_verify((n67 / source.name).read_bytes())
            self.assertEqual((w, h), (336, 433))
            stride = width * 4
            self.assertEqual(actual, rgba[:259 * stride] + rgba[343 * stride:])
            self.assertNotIn("loader_autostart.bin", build.loader_resources("n67"))
            self.assertIn("loader_autostart.bin", build.loader_resources("p67"))

    def test_only_n67_ships_the_stock_notification_slot(self):
        from toolchain.imagegen import decode_lvgl8
        name = build.N67_NOTICE_ICON
        for device in ("p65", "p67"):
            self.assertNotIn(name, build.core_resources(device_id=device))
        self.assertIn(name, build.core_resources(device_id="n67"))
        with tempfile.TemporaryDirectory() as directory:
            out = build.prepare_target_assets("n67-3.1.190", "lvgl8", "n67", dist=Path(directory))
            for icon, size in [(name, 48), ("settings_chaos_icon.bin", 64), ("chaos_icon.bin", 112)]:
                pixels, w, h = decode_lvgl8((out / icon).read_bytes())
                self.assertEqual((w, h), (size, size))
                self.assertIn(255, pixels[3::4])

    def test_both_targets_generate_distinct_bindings_and_exact_identity(self):
        with tempfile.TemporaryDirectory() as directory:
            generated = {}
            for target in ("p67-3.101.043", "n67-3.1.190"):
                device, firmware, symbols = build.load_target_config(target)
                output = Path(directory) / target
                output.mkdir()
                build.generate_bindings(symbols, target, output / "symbols.rs")
                build.generate_identity(device, firmware, output / "identity.rs")
                generated[target] = (output / "symbols.rs").read_text()
                identity = (output / "identity.rs").read_text()
                self.assertIn(device["device_name"], identity)
                self.assertIn(firmware["firmware_build"], identity)
                self.assertIn('REQUIRE_BUILD_IDENTITY: bool = false',identity)
                self.assertIn(f'BOOT_VERSION_ADDRESS: usize = 0x{firmware["boot_identity"]["version_address"]:08X}', identity)
            self.assertIn("0x0C4497CD", generated["n67-3.1.190"])
            self.assertIn("0x0CA6A30D", generated["p67-3.101.043"])
            self.assertNotIn("0x0CA6A30D", generated["n67-3.1.190"])

    def test_p67_resource_bounds_match_each_ap(self):
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory) / "identity.rs"
            for model, version, size in (("p67", "3.101.043", 13795728),
                                         ("p67", "4.103.053", 14737900),
                                         ("p65", "3.100.031", 11797884)):
                profile = build.FIRMWARES_DIR / f"{model}-{version}" / "profile.toml"
                fw = build.tomllib.loads(profile.read_text())
                device = build.tomllib.loads((build.DEVICES_DIR / model / "device.toml").read_text())
                build.generate_identity(device, fw, out)
                self.assertIn(f"AP_SIZE_BYTES: u32 = {size};", out.read_text())
                for bad in (None, True, 0, -1, 0xF40001):
                    with self.assertRaisesRegex(ValueError, f"{model.upper()} AP size"):
                        build.generate_identity(device, dict(fw, ap_size_bytes=bad), out)

    def test_invalid_target_and_backend_never_select_an_implicit_default(self):
        with self.assertRaises(SystemExit):
            build.load_target_config("unregistered-target")
        device, firmware, _ = build.load_target_config("n67-3.1.190")
        invalid = []
        for key, value in (("ui_abi", "lvgl9"), ("ui_abi", None),
                           ("target_id", "p67-3.101.043"), ("ap_sha256", "0" * 64)):
            candidate = copy.deepcopy(firmware)
            candidate[key] = value
            invalid.append(candidate)
        candidate = copy.deepcopy(firmware)
        candidate["loader"]["type"] = "unknown"
        invalid.append(candidate)
        for candidate in invalid:
            with self.subTest(candidate=candidate), patch.object(build.tomllib, "load", side_effect=[candidate, device]):
                with self.assertRaises(SystemExit):
                    build.load_target_config("n67-3.1.190")

    def test_n67_installer_requires_the_whole_native_transport(self):
        device, firmware, _ = build.load_target_config("n67-3.1.190")
        names = build.core_resources(device_id="n67") + ["chaos_core.bin", "chaos_core.n67b", "n67-stage1.bin", "n67_backend.bin"]
        payloads = {name: {"size": 1, "adler32": 1} for name in names}
        source = (build.ROOT / "loader/watchface/loader.lua").read_text(encoding="utf-8")
        arguments = (source, "0.1.0", "/data/chaos/assets/" + "a" * 64)
        options = dict(device_id=device["device_id"], firmware_version=firmware["firmware_version"], native_loader=True)
        rendered = build.render_loader(*arguments, payloads, **options)
        self.assertIn('local TARGET_DEVICE = "n67"', rendered)
        self.assertIn('local TARGET_FIRMWARE = "3.1.190"', rendered)
        self.assertIn('local NATIVE_LOADER = true', rendered)
        for name in [build.N67_NOTICE_ICON, *names[-3:]]:
            partial = payloads.copy()
            del partial[name]
            with self.assertRaises(ValueError):
                build.render_loader(*arguments, partial, **options)

    def test_n67_boot_inject_is_loader_opt_in_and_not_an_rc_registration(self):
        device, firmware, _ = build.load_target_config("n67-3.1.190")
        names = build.core_resources(device_id="n67") + ["chaos_core.bin", "chaos_core.n67b", "n67-stage1.bin", "n67_backend.bin"]
        payloads = {name: {"size": 1, "adler32": 1} for name in names}
        source = (build.ROOT / "loader/watchface/loader.lua").read_text(encoding="utf-8")
        rendered = build.render_loader(
            source, "0.1.0", "/data/chaos/assets/" + "a" * 64, payloads,
            device_id=device["device_id"], firmware_version=firmware["firmware_version"],
            native_loader=True,
        )
        self.assertIn('local NATIVE_LOADER = true', rendered)
        self.assertIn('local BOOT_INJECT_CFG = CHAOS_DIR .. "/boot-inject.cfg"', rendered)
        self.assertIn('if not ok or not NATIVE_LOADER then return ok, err end', rendered)
        self.assertIn('if ok and NATIVE_LOADER and state.compatible and state.inject_launcher', rendered)
        self.assertIn('read_all(BOOT_INJECT_CFG) ~= string.char(1)', rendered)
        self.assertIn('install_core()', rendered)
        self.assertNotIn("loader_autostart.bin", build.loader_resources("n67"))
        self.assertIn("loader_autostart.bin", build.loader_resources("p67"))
        self.assertEqual(build.loader_boot_inject("n67"), "loader-watchface")
        self.assertEqual(build.loader_boot_inject("p67"), "none")
