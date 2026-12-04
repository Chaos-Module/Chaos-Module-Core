"""The shared artwork must preserve every RGBA pixel on both UI ABIs."""
from pathlib import Path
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
