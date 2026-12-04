"""Thumb MOVW/MOVT REL fixups for the optional host ARM execution audit.

AAELF32: https://github.com/ARM-software/abi-aa/blob/main/aaelf32/aaelf32.rst
Both instructions encode a signed 16-bit initial addend; MOVT does not shift it.
This is not a replacement for the device's native loader.
"""


def relocate_mov(h1, h2, target, kind, thumb=False):
    expected = {47: 0xF240, 48: 0xF2C0}.get(kind)
    if expected is None or h1 & 0xFBF0 != expected or h2 & 0x8000:
        raise ValueError("invalid Thumb MOV relocation/instruction")
    immediate = ((h1 & 15) << 12) | (((h1 >> 10) & 1) << 11) | (((h2 >> 12) & 7) << 8) | (h2 & 255)
    addend = immediate - 0x10000 if immediate & 0x8000 else immediate
    value = ((target & ~1 if thumb else target) + addend) & 0xFFFFFFFF
    value = ((value | int(thumb)) & 0xFFFF) if kind == 47 else value >> 16
    return ((h1 & ~0x040F) | (((value >> 11) & 1) << 10) | ((value >> 12) & 15),
            (h2 & ~0x70FF) | (((value >> 8) & 7) << 12) | (value & 255))
