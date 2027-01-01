# SPDX-License-Identifier: Apache-2.0
"""A clean Core build must never need a paid checkout or embed its bytes."""
import json
from pathlib import Path
import tempfile
import tomllib
import unittest
from unittest.mock import patch

import build
from toolchain.detached_cube import approval


def profile(target):
    path = build.FIRMWARES_DIR / target / "profile.toml"
    return tomllib.loads(path.read_text())


class DetachedApproval(unittest.TestCase):
    def test_only_exact_target_has_an_external_slot(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(build, "BUILD_DIR", Path(tmp)):
            for target in ("p65-3.100.031", "p67-3.101.043", "p67-4.103.053", "n67-3.1.190"):
                specs, report, assets = build.prepare_cube_intake(profile(target), Path(tmp), [], bundled=True)
                self.assertFalse(assets or report["packages"] or list(Path(tmp).glob("*.cube")))
                count = int(target in ("p65-3.100.031", "p67-3.101.043", "n67-3.1.190"))
                self.assertEqual(len(report["detached"]), count)
                self.assertEqual(specs.read_text().count("role: 4,"), count)
                self.assertEqual(specs.read_text().count("const UPDATE_POLICY:"), count)
                if count:
                    self.assertIn("bundled: None", specs.read_text())
                    slot, = report["detached"]
                    self.assertNotIn("artifact", slot)
                    self.assertIn("feature_pack " + slot["catalog_sha256"], specs.read_text())
                    if target == "n67-3.1.190":
                        self.assertTrue(slot["updates"]["a_image"].endswith("a.n67b"))
                        self.assertTrue(slot["updates"]["b_image"].endswith("b.n67b"))
                    if target in ("p65-3.100.031", "n67-3.1.190"):
                        self.assertNotIn("package_sha256", slot)
                        self.assertIn("baseline: 0", specs.read_text())
                        self.assertIn("archive: Artifact { size: 0,", specs.read_text())
                    else:
                        self.assertNotIn("feature_pack " + slot["package_sha256"], specs.read_text())
                    self.assertEqual(len(set(slot["updates"].values())), 6)
                    self.assertTrue(all(x.startswith(slot["data_directory"] + "/")
                                        for x in slot["updates"].values()))

    def test_external_file_cannot_claim_privileged_id(self):
        for identifier in ("feature_pack", "health_data_edit"):
            with patch("toolchain.cube_package.prepare_device_package", return_value=({"id": identifier}, b"x")):
                with self.assertRaisesRegex(ValueError, "Reserved Cube"):
                    build.prepare_cube_intake(profile("p67-3.101.043"), Path("."), [Path("unused")])

    def test_reject_malformed_pins_and_reuse_across_targets(self):
        fw = profile("p67-3.101.043")
        name = "feature-pack.json"
        pin = json.loads((build.FIRMWARES_DIR / fw["target_id"] / name).read_text())
        with tempfile.TemporaryDirectory() as tmp:
            for field, value in (("id", "other"), ("version", "1"), ("ap_sha256", "1"*64),
                                 ("module_bytes", 0), ("module_offset", pin["size_bytes"]),
                                 ("module_sha256", "f"*63), ("source", "payload"),
                                 ("home_pages", []), ("home_pages", [True]), ("home_pages", [0]),
                                 ("home_pages", [3, 3]), ("home_pages", [256]),
                                 ("update_public_key", "00"*32), ("update_public_key", "ca"*31),
                                 ("version_code", True), ("version_code", 0), ("version_code", 2**32)):
                (Path(tmp) / name).write_text(json.dumps({**pin, field: value}))
                with self.assertRaises(ValueError):
                    approval(Path(tmp), fw)
            (Path(tmp) / name).write_text(json.dumps(pin))
            with self.assertRaises(ValueError):
                approval(Path(tmp), profile("p67-4.103.053"))

    def test_signed_only_policy_is_target_specific_and_cannot_grant_legacy(self):
        fw = profile('p65-3.100.031')
        name = 'feature-pack.json'
        pin = json.loads((build.FIRMWARES_DIR / fw['target_id'] / name).read_text())
        other = profile('p67-3.101.043')
        self.assertNotEqual(pin['update_public_key'], approval(build.FIRMWARES_DIR / other['target_id'], other)['update_public_key'])
        with tempfile.TemporaryDirectory() as tmp:
            for field, value in [('version_code', 1), ('version_code', False), ('package_sha256', '3'*64),
                                 ('ap_sha256', other['ap_sha256']), ('target_id', other['target_id'])]:
                (Path(tmp) / name).write_text(json.dumps({**pin, field: value}))
                with self.assertRaises(ValueError):
                    approval(Path(tmp), fw)
            (Path(tmp) / name).write_text(json.dumps(pin))
            for bad in (other, dict(fw, cube_target=other['cube_target'])):
                with self.assertRaises(ValueError):
                    approval(Path(tmp), bad)
