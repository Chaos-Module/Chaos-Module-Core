"""Target settings evidence must fail closed before emitting bindings.

    python3 -m unittest discover -s tests -p test_settings_abi.py
"""
import copy
import os
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import build


class SettingsAbiTests(unittest.TestCase):
    def setUp(self):
        self.target = "p67-3.101.043"
        self.abi = tomllib.loads((build.FIRMWARES_DIR / self.target / "abi/settings.toml").read_text())
        self.io_abi = tomllib.loads((build.FIRMWARES_DIR / self.target / "abi/io.toml").read_text())
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.abi_path = self.root / self.target / "abi/settings.toml"
        self.abi_path.parent.mkdir(parents=True)
        (self.abi_path.parent / "io.toml").touch()
        self.out = self.root / "bindings.rs"

    def generate(self, abi):
        with patch.object(build, "FIRMWARES_DIR", self.root), patch.object(build.tomllib, "load", side_effect=[abi, self.io_abi]):
            self.abi_path.touch()
            build.generate_bindings([{"name": "app_install", "address": 0xca6a30d}], self.target, self.out)

    def test_verified_target_emits_exact_fingerprint(self):
        self.generate(self.abi)
        output = self.out.read_text()
        self.assertIn("SETTINGS_ORIGINAL_VTABLE: [u32; 10]", output)
        self.assertIn("0x0C5663A9", output)
        self.assertIn("SETTINGS_LIVE_VTABLE_OFFSET: u32 = 0x5C", output)
        self.assertIn("FS_O_RDONLY: i32 = 0x1", output)
        self.assertIn("FS_O_TRUNC: i32 = 0x20", output)

    def test_unchanged_bindings_preserve_the_compiler_input_mtime(self):
        self.generate(self.abi)
        timestamp = 1_600_000_000_000_000_000
        os.utime(self.out, ns=(timestamp, timestamp))
        self.generate(self.abi)
        self.assertEqual(self.out.stat().st_mtime_ns, timestamp)

    def test_invalid_io_flags_are_rejected(self):
        for value in [0, -1, 3, True, "1", 0x80000000, 2]:
            with self.subTest(value=value):
                self.io_abi["o_rdonly"] = value
                with self.assertRaises(SystemExit):
                    self.generate(self.abi)
                self.assertFalse(self.out.exists())

    def test_invalid_evidence_never_creates_bindings(self):
        mutations = [
            ("target_id", "p67-other"), ("schema", 2),
            ("original_vtable", [0] * 10), ("original_vtable", [1] * 9),
            ("live_vtable_offset", 3), ("ram_start", 0),
            ("ram_start", 0x21000000), ("ram_end", 0xfffffffc),
            ("min_rows", 11), ("max_rows", 0xffffffff),
            ("max_rows", True), ("max_rows", "10"),
        ]
        for key, value in mutations:
            with self.subTest(key=key, value=value):
                abi = copy.deepcopy(self.abi)
                abi[key] = value
                with self.assertRaises(SystemExit):
                    self.generate(abi)
                self.assertFalse(self.out.exists())

    def test_missing_target_evidence_is_rejected(self):
        with patch.object(build, "FIRMWARES_DIR", self.root):
            with self.assertRaises(SystemExit):
                build.generate_bindings([], self.target, self.out)
        self.assertFalse(self.out.exists())


if __name__ == "__main__":
    unittest.main()
