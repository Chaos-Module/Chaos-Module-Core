"""Exact-target gates independent of the private firmware files."""
from pathlib import Path
import subprocess
import tempfile
import tomllib
import unittest

import build

TARGET = "p65-3.100.031"


class P65Target(unittest.TestCase):
    def test_pending_target_is_never_an_installable_core(self):
        self.assertIn(TARGET, build.discover_targets(pending=True))
        self.assertNotIn(TARGET, build.discover_targets())
        with self.assertRaisesRegex(SystemExit, "native ABI"):
            build.load_target_config(TARGET)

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
