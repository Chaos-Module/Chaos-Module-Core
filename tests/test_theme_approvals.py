"""Only exact-target, bundled approvals confer the optional theme roles."""
from pathlib import Path
import tempfile
import tomllib
import unittest
from unittest.mock import patch

import build


class ThemeApprovals(unittest.TestCase):
    def test_only_bundled_p67_assigns_the_separate_icon_request_role(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(build, "BUILD_DIR", Path(tmp)):
            for target in ("p67-3.101.043", "p67-4.103.053", "n67-3.1.190"):
                profile = tomllib.loads((build.FIRMWARES_DIR / target / "profile.toml").read_text())
                for bundled in (False, True):
                    for identifier, role in (("system_about", 5), ("system_appearance", 3), ("application_management", 6 if target=="p67-3.101.043" else 0), ("other", 0)):
                        with self.subTest(target=target, bundled=bundled, id=identifier):
                            meta = dict(id=identifier, name=identifier, version="1", module_offset=1,
                                        module_bytes=1, size_bytes=2, module_sha256="11"*32,
                                        package_sha256="22"*32, resources=[])
                            with patch("toolchain.cube_package.prepare_device_package",
                                       return_value=(meta, b"ab")):
                                for untrusted in (None, {identifier: "ff"*32}):
                                    unprivileged, report, _ = build.prepare_cube_intake(
                                        profile, Path(tmp), [Path("fixture")], bundled=bundled,
                                        official_hashes=untrusted)
                                    self.assertIn("role: 0,", unprivileged.read_text())
                                    self.assertFalse(report["initial_home_tools"])
                                # Every invocation regenerates the same approval file.
                                specs, report, _ = build.prepare_cube_intake(
                                    profile, Path(tmp), [Path("fixture")], bundled=bundled,
                                    official_hashes={identifier: "22"*32})
                            expect = role if bundled and target.startswith("p67-") else 0
                            if target == "n67-3.1.190" and bundled and identifier in ("application_management", "system_appearance"):
                                expect = 6 if identifier == "application_management" else 3
                            self.assertIn(f"role: {expect},", specs.read_text())
                            home = bundled and identifier in ("system_appearance", "application_management")
                            self.assertEqual(report["initial_home_tools"], [identifier] if home else [])
