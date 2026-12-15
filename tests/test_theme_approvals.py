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
                    for identifier, role in (("system_about", 5), ("system_appearance", 3), ("other", 0)):
                        with self.subTest(target=target, bundled=bundled, id=identifier):
                            meta = dict(id=identifier, name=identifier, version="1", module_offset=1,
                                        module_bytes=1, size_bytes=2, module_sha256="11"*32,
                                        package_sha256="22"*32, resources=[])
                            with patch("toolchain.cube_package.prepare_device_package",
                                       return_value=(meta, b"ab")):
                                specs, _, _ = build.prepare_cube_intake(profile, Path(tmp), [Path("fixture")],
                                                                        bundled=bundled)
                            expect = role if bundled and target.startswith("p67-") else 0
                            self.assertIn(f"role: {expect},", specs.read_text())
