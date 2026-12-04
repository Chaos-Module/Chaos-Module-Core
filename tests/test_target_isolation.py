"""Target selection must never silently bind N67 code to p67 addresses/ABI."""
import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
import build


class TargetIsolationTests(unittest.TestCase):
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
                self.assertIn('REQUIRE_BUILD_IDENTITY: bool = '+('false' if target.startswith('n67-') else 'true'),identity)
                self.assertIn(f'BOOT_VERSION_ADDRESS: usize = 0x{firmware["boot_identity"]["version_address"]:08X}', identity)
            self.assertIn("0x0C4497CD", generated["n67-3.1.190"])
            self.assertIn("0x0CA6A30D", generated["p67-3.101.043"])
            self.assertNotIn("0x0CA6A30D", generated["n67-3.1.190"])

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
        names = build.CORE_RESOURCES + ["chaos_core.bin", "chaos_core.n67b", "n67-stage1.bin", "n67_backend.bin"]
        payloads = {name: {"size": 1, "adler32": 1} for name in names}
        source = (build.ROOT / "loader/watchface/loader.lua").read_text()
        arguments = (source, "0.1.0", "/data/chaos/assets/" + "a" * 64, firmware["firmware_build"])
        options = dict(device_id=device["device_id"], firmware_version=firmware["firmware_version"], native_loader=True)
        rendered = build.render_loader(*arguments, payloads, **options)
        self.assertIn('local TARGET_DEVICE = "n67"', rendered)
        self.assertIn('local TARGET_FIRMWARE = "3.1.190"', rendered)
        self.assertIn('local NATIVE_LOADER = true', rendered)
        for name in names[-3:]:
            partial = payloads.copy()
            del partial[name]
            with self.assertRaises(ValueError):
                build.render_loader(*arguments, partial, **options)
