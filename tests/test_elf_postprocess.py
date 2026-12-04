"""Regression fixtures for recursive ARM runtime helper relocations."""
import struct
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from toolchain.elf_postprocess import validate_and_postprocess


def module_fixture(edges, alias=False):
    names = b"\0__aeabi_memcpy\0memcpy\0__aeabi_memcpy4\0"
    symbols = bytearray(16)
    for name, value in [("__aeabi_memcpy", 1), ("memcpy", 5)] + ([("__aeabi_memcpy4", 1)] if alias else []):
        symbols += struct.pack("<IIIBBH", names.index(name.encode()), value, 4, 0x12, 0, 1)
    strings = b"\0.text\0.init_array\0.symtab\0.strtab\0.shstrtab\0.rel.text\0"
    # name, type, flags, payload, link, info, entry size
    sections = [
        (".text", 1, 6, b"\xff\xf7\xfe\xff" * 2, 0, 0, 0),
        (".init_array", 14, 3, b"\0" * 4, 0, 0, 4),
        (".symtab", 2, 0, symbols, 4, 1, 16),
        (".strtab", 3, 0, names, 0, 0, 0),
        (".shstrtab", 3, 0, strings, 0, 0, 0),
        (".rel.text", 9, 0, b"".join(struct.pack("<II", off, target << 8 | kind)
                                      for off, target, kind in edges), 3, 1, 8),
    ]
    blob, headers = bytearray(52), [b"\0" * 40]
    for name, kind, flags, payload, link, info, entry in sections:
        blob += b"\0" * (-len(blob) % 4)
        offset = len(blob)
        blob += payload
        headers.append(struct.pack("<IIIIIIIIII", strings.index(name.encode()), kind,
                                   flags, 0, offset, len(payload), link, info, 4, entry))
    blob += b"\0" * (-len(blob) % 4)
    table = len(blob)
    blob += b"".join(headers)
    ident = b"\x7fELF\x01\x01\x01" + b"\0" * 9
    struct.pack_into("<16sHHIIIIIHHHHHH", blob, 0, ident, 1, 40, 1, 0, 0, table,
                     0, 52, 0, 0, 40, len(headers), 5)
    return blob


class MemoryHelperRelocationTests(unittest.TestCase):
    def verify(self, edges, *, alias=False, rejected=False):
        with tempfile.TemporaryDirectory() as directory:
            source, output = Path(directory) / "core.elf", Path(directory) / "core.ko"
            source.write_bytes(module_fixture(edges, alias))
            if rejected:
                with self.assertRaisesRegex(ValueError, "Recursive memory helper call"):
                    validate_and_postprocess(source, output)
                self.assertFalse(output.exists())
            else:
                report = validate_and_postprocess(source, output)
                self.assertEqual(output.read_bytes(), source.read_bytes())
                self.assertEqual(report["undefined_symbols"], 0)
                self.assertEqual(report["memory_helpers_checked"], 2)

    def test_nonrecursive_wrapper_is_accepted(self):
        self.verify([(0, 2, 10)])

    def test_direct_tail_recursion_is_rejected_before_copying(self):
        self.verify([(0, 1, 30)], rejected=True)

    def test_alias_at_the_same_entry_is_still_recursive(self):
        self.verify([(0, 3, 30)], alias=True, rejected=True)

    def test_indirect_memory_helper_cycle_is_rejected(self):
        self.verify([(0, 2, 10), (4, 1, 30)], rejected=True)


if __name__ == "__main__":
    unittest.main()
