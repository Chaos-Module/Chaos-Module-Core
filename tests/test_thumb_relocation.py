import unittest
from toolchain.thumb_relocation import relocate_mov


class ThumbMovAuditTests(unittest.TestCase):
    def test_object_address_preserves_register_and_unaligned_byte_offset(self):
        self.assertEqual(relocate_mov(0xF240, 0x0800, 0x1005038F, 47), (0xF240, 0x388F))
        self.assertEqual(relocate_mov(0xF2C0, 0x0800, 0x1005038F, 48), (0xF2C1, 0x0805))

    def test_negative_initial_addend_is_signed_for_both_instructions(self):
        self.assertEqual(relocate_mov(0xF64F, 0x73FF, 0x10050000, 47), (0xF64F, 0x73FF))
        self.assertEqual(relocate_mov(0xF6CF, 0x73FF, 0x10050000, 48), (0xF2C1, 0x0304))

    def test_thumb_tag_and_invalid_opcode(self):
        self.assertEqual(relocate_mov(0xF240, 0x0000, 0x10050001, 47, True), (0xF240, 0x0001))
        with self.assertRaises(ValueError):
            relocate_mov(0xF2C0, 0x0800, 0x1005038F, 47)
