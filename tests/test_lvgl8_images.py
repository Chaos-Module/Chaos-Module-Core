"""The shared artwork must preserve every RGBA pixel on both UI ABIs."""
from pathlib import Path
import tempfile
import struct
import unittest
from toolchain.imagegen import encode_lvgl8, decode_for_verify, ImageGenError
import build

class Lvgl8Images(unittest.TestCase):
    def test_all_existing_component_and_installer_images_convert_losslessly(self):
        for name in build.LOADER_RESOURCES + build.CORE_RESOURCES:
            with self.subTest(name=name):
                expected=decode_for_verify((build.ASSET_SRC/name).read_bytes())
                encoded=encode_lvgl8(*expected)
                self.assertEqual(decode_for_verify(encoded), expected)
                self.assertEqual(struct.unpack_from('<I',encoded)[0]&1023,5)

    def test_invalid_native_images_are_rejected(self):
        for raw,w,h in [(b'',1,1),(b'1234',0,1),(b'1234',2048,1)]:
            with self.assertRaises(ImageGenError): encode_lvgl8(raw,w,h)
        for raw in [b'\5',struct.pack('<I',5),struct.pack('<I',5|1<<10|1<<21)]:
            with self.assertRaises(ImageGenError): decode_for_verify(raw)

    def test_n67_installer_pages_match_the_touch_layout(self):
        from toolchain.imagegen import decode_lvgl8
        with tempfile.TemporaryDirectory() as folder:
            assets = build.prepare_target_assets("n67-3.1.190", "lvgl8", "n67", dist=Path(folder))
            for name in build.loader_resources("n67"):
                with self.subTest(name=name):
                    _, width, height = decode_lvgl8((assets / name).read_bytes())
                    self.assertEqual((width, height), (336, 433 if name == "loader_settings.bin" else 480))

    def test_incompatible_format_cannot_overwrite_n67_assets(self):
        with tempfile.TemporaryDirectory() as folder:
            with self.assertRaisesRegex(ValueError, "LVGL8"):
                build.prepare_target_assets("n67-3.1.190", "lvgl9", "n67", dist=Path(folder))
            self.assertFalse((Path(folder) / "assets").exists())
