"""Legacy watchface/resource validation with no user font, icon or KO fixtures."""
import struct
import tempfile
import unittest
from pathlib import Path

from installer.package import SCRIPT_OFF, WF_MAGIC
from toolchain.legacy_theme import PAYLOAD, resource
from toolchain.theme_icons import validate_static


def watchface(entries):
    b = bytearray(SCRIPT_OFF + (len(entries) + 1) * 16)
    struct.pack_into("<I", b, 0, WF_MAGIC)
    struct.pack_into("<I", b, 28, 1)
    struct.pack_into("<II", b, 0xD8, len(entries), SCRIPT_OFF)
    for i, (name, data) in enumerate(entries):
        block = struct.pack("<I16x", len(data) | len(name) << 24) + name + data
        struct.pack_into("<H1xB4xII", b, SCRIPT_OFF + i * 16, i, 5, len(b), len(block))
        b.extend(block)
    return b


class LegacyTheme(unittest.TestCase):
    def read(self, data, kind="font"):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "package.bin"
            p.write_bytes(data)
            return resource(p, kind)

    def test_isolate_data(self):
        item = PAYLOAD["font"], b"sfnt"
        raw = watchface([(b"_lua/fontpack/main.lua", b"error()"),
                         (b"_lua/fontpack/chaos_sup.ko", b"never"), item])
        self.assertEqual(self.read(raw), b"sfnt")
        self.assertEqual(self.read(b"bare font"), b"bare font")
        self.assertRaises(ValueError, self.read, raw, "icons")
        for b in (watchface([item, item]), raw[:-1], raw + b"x", raw[:200],
                  watchface([item, (PAYLOAD["icons"], b"CIPK")])):
            self.assertRaises(ValueError, self.read, b)
        for offset, value in [(28, 2), (0xd8, 0xffffffff), (0xdc, 12),
                              (SCRIPT_OFF + 8, 1), (SCRIPT_OFF + 24, 400)]:
            invalid = bytearray(raw)
            struct.pack_into("<I", invalid, offset, value)
            self.assertRaises(ValueError, self.read, invalid)

    def test_indexed_runs(self):
        def image(body):
            return struct.pack("<4B2H4I", 25, 10, 8, 0, 2, 1, 2, 1, len(body), 1026) + body
        prefix = bytes([127, 0]) * 8
        self.assertEqual(validate_static(image(prefix + bytes([10, 0]))), (2, 1))
        self.assertEqual(validate_static(image(prefix + bytes([138]) + bytes(10))), (2, 1))
        for tail in (b"", bytes([11, 0]), bytes([10]), bytes([0, 0, 10, 0]),
                     bytes([138]) + bytes(9), bytes([10, 0, 1, 0])):
            self.assertRaises(ValueError, validate_static, image(prefix + tail))


if __name__ == "__main__":
    unittest.main()
