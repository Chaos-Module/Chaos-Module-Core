# SPDX-License-Identifier: Apache-2.0
"""Regression tests for N67 native file images and installer artwork."""
import struct
import unittest

import build
from toolchain.imagegen import compact_lvgl8, decode_for_verify, encode_lvgl8, ImageGenError
from toolchain.n67_artwork import compose
from toolchain.assets import without_autostart_row


class N67Artwork(unittest.TestCase):
    def test_odd_rows_and_transparency(self):
        for colors, cf in ((2, 7), (4, 8), (16, 9), (256, 10), (257, 5)):
            with self.subTest(colors=colors):
                rgba = b"".join(struct.pack("<I", i % colors * 0x010203) for i in range(131 * 9))
                raw = encode_lvgl8(rgba, 131, 9)
                result = compact_lvgl8(raw)
                self.assertEqual(cf, result[0])
                self.assertEqual((rgba, 131, 9), decode_for_verify(result))
                self.assertLessEqual(len(result), len(raw))
                self.assertEqual(result, compact_lvgl8(raw))

    def test_smaller_than_palette_and_malformed_images(self):
        tiny = encode_lvgl8(b"rgba", 1, 1)
        self.assertEqual(tiny, compact_lvgl8(tiny))
        for bad in (b"\x07", b"\x08\x00\x00\x00", b"\x09\x04\x20\x00", b"\x0a\x05\x20\x00"):
            with self.assertRaises(ImageGenError):
                decode_for_verify(bad)

    def test_msb_first_and_padding(self):
        raw = encode_lvgl8((b"abcd" + b"wxyz" * 8) * 2, 9, 2)
        indexed = compact_lvgl8(raw)
        self.assertEqual(indexed[4:12], b"cbadyxwz")
        self.assertEqual(indexed[12:], b"\x7f\x80\x7f\x80")

    def test_release_layers_and_source_art(self):
        pages = {}
        for name in build.loader_resources("n67"):
            image = decode_for_verify((build.ASSET_SRC / name).read_bytes())
            if name == "loader_settings.bin":
                image = without_autostart_row(*image)
            pages[name] = encode_lvgl8(*image)
        art, slices = compose(pages)
        self.assertLess(sum(len(body) for _, body in slices), 200_000)
        self.assertEqual(set(art), {"PAGE", "SETTINGS"})
        self.assertEqual(len(slices), len(dict(slices)))
        for name, data in slices:
            self.assertIn('"' + name + '"', art["PAGE"])
            decode_for_verify(data)
        with self.assertRaises(ValueError):
            compose({})
        changed = bytearray(pages["loader_main.bin"])
        changed[4 + 4 * (336 * 180 + 164)] ^= 1
        with self.assertRaises(ValueError):
            compose({**pages, "loader_main.bin": bytes(changed)})


if __name__ == "__main__":
    unittest.main()
