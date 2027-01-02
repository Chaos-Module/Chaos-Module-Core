"""The public checkout can build a self-contained installer without Research."""
import struct
import tempfile
import tomllib
import unittest
from pathlib import Path
from xml.etree import ElementTree

from installer.package import _header, build_installer_package
from toolchain.preview import encode_preview
from toolchain.watchface_project import build_project


ROOT = Path(__file__).resolve().parents[1]
TARGET = "p67-3.101.043"


class InstallerPackageTests(unittest.TestCase):
    def test_editor_without_explicit_dimensions_uses_the_carrier_device(self):
        for target, size in (("p65-3.100.031", "432x514"), (TARGET, "336x480")):
            profile = tomllib.loads((ROOT / "firmwares" / target / "profile.toml").read_text())
            with self.subTest(target=target), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                options = dict(lua_name="loader.lua", assets=[], resource_bin=_header(profile, 0x198),
                               preview_png=None, title="A & B", device_type=target.split("-")[0].upper(),
                               version="2.0.0")
                build_project(root, pkg=profile["installer"]["watchface_id"], **options)
                description = ElementTree.parse(root / "description.xml")
                self.assertEqual(description.findtext("size"), size)
                self.assertEqual(description.findtext("name"), "A & B")
                with self.assertRaisesRegex(ValueError, "project ID"):
                    build_project(root, pkg="111111111111", **options)

    def test_watchface_id_accepts_only_twelve_digits_or_twelve_letters(self):
        profile = tomllib.loads((ROOT / "firmwares" / TARGET / "profile.toml").read_text())
        for value in ("012345678901", "ABCdefGHIjkl"):
            profile["installer"]["watchface_id"] = value
            self.assertEqual(_header(profile, 0x198)[0x28:0x35], value.encode() + b"\0")
        for value in ("12345678901", "ABCDEFGHIJKLM", "12345678901a", "ABCDEFGHIJK!"):
            profile["installer"]["watchface_id"] = value
            with self.assertRaises(ValueError):
                _header(profile, 0x198)

    def test_p67_post_ota_installer_can_replace_the_previous_catalog(self):
        def installer(target):
            path = ROOT / "firmwares" / target / "profile.toml"
            return tomllib.loads(path.read_text(encoding="utf-8"))["installer"]

        before = installer(TARGET)
        after = installer("p67-4.103.053")
        self.assertEqual(after["watchface_id"], before["watchface_id"])
        self.assertGreater(after["container_version"], before["container_version"])

    def test_container_uses_selected_profile_and_generated_preview(self):
        profile = tomllib.loads((ROOT / "firmwares" / TARGET / "profile.toml").read_text(encoding="utf-8"))
        preview = encode_preview(ROOT / "loader/watchface/assets/loader_main.bin")
        with tempfile.TemporaryDirectory() as directory:
            loader = Path(directory) / "loader.lua"
            loader.write_bytes(b"return true\n")
            installer = Path(directory) / "installer.bin"
            build_installer_package(TARGET, profile, loader, [], installer, preview)
            container = installer.read_bytes()
            magic, version = struct.unpack_from("<II", container)
            self.assertEqual(magic, 0x1234A55A)
            self.assertGreater(version, 0x00010214, "P67 must upgrade the 1.2.20 all-in-one installer")
            self.assertEqual(container[0x28:0x35], b"979820260926\0")
            self.assertTrue(container[0x68:].startswith("Chaos 安装器 10p 3.101.043\0".encode()))
            offset, = struct.unpack_from("<I", container, 0x20)
            self.assertEqual(struct.unpack_from("<II", container, 0xA8), (0x80000000, offset))
            self.assertEqual(container[offset:offset + len(preview)], preview)
            first, = struct.unpack_from("<I", container, 0x160)
            self.assertEqual(first, offset + len(preview))
            with self.assertRaisesRegex(ValueError, "profile"):
                build_installer_package("p67-other", profile, loader, [], installer, preview)
            with self.assertRaisesRegex(ValueError, "preview"):
                build_installer_package(TARGET, profile, loader, [], installer, b"PNG")

    def test_n67_preserves_its_installer_identity(self):
        target = "n67-3.1.190"
        profile = tomllib.loads((ROOT / "firmwares" / target / "profile.toml").read_text(encoding="utf-8"))
        preview = encode_preview(ROOT / "loader/watchface/assets/loader_main.bin")
        with tempfile.TemporaryDirectory() as directory:
            loader = Path(directory) / "loader.lua"
            loader.write_bytes(b"return true\n")
            installer = Path(directory) / "installer.bin"
            build_installer_package(target, profile, loader, [], installer, preview)
            container = installer.read_bytes()
            self.assertEqual(struct.unpack_from("<II", container), (0x1234A55A, 0x00010001))
            self.assertEqual(container[0x28:0x35], b"979820260926\0")
            self.assertTrue(container[0x68:].startswith("Chaos 安装器 9p 3.1.190\0".encode()))
