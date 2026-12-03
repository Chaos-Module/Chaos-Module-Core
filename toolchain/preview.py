#!/usr/bin/env python3
"""Watchface preview image encoding (Apache-2.0).

The container's preview slot does not hold a PNG. It holds a small header plus
an RLE-compressed 336x480 image:

    offset 0   u16  0x0410      (observed constant on stock watchfaces)
    offset 2   u16  0
    offset 4   u16  width
    offset 6   u16  height
    offset 8   u32  length of everything after this header (mark + stream)
    offset 12  4B   RLE marker e0 21 a5 5a
    offset 16  ...  RLE stream

Claiming to be a preview but shipping the PNG bytes (the previous version) is
worse than shipping none: the device decodes whatever is in this slot.
"""

from __future__ import annotations

import struct
from pathlib import Path

PREVIEW_MAGIC = 0x0410
RLE_MARK = bytes.fromhex("e021a55a")
HEADER_LEN = 12


def encode_preview(bin_path: Path) -> bytes:
    """Re-wrap an LVGL I8 image bin as the watchface preview blob."""
    blob = bin_path.read_bytes()
    if len(blob) < 24:
        raise ValueError(f"{bin_path} is too short to be a compressed LVGL bin")

    magic, cf, flags, width, height, _stride, _resv = struct.unpack_from("<BBHHHHH", blob, 0)
    if magic != 0x19:
        raise ValueError(f"{bin_path}: unexpected LVGL magic 0x{magic:02X}")
    if not (flags & 0x0008):
        raise ValueError(f"{bin_path}: preview source must be RLE compressed")
    if cf != 0x0A:
        raise ValueError(f"{bin_path}: preview source must be I8, got 0x{cf:02X}")

    method, csize, _dsize = struct.unpack_from("<III", blob, 12)
    if method != 1:
        raise ValueError(f"{bin_path}: unsupported compression method {method}")

    stream = blob[24:24 + csize]
    head = struct.pack("<HHHHI", PREVIEW_MAGIC, 0, width, height, 4 + len(stream))
    return head + RLE_MARK + stream


def write_preview(bin_path: Path, out_path: Path) -> dict:
    blob = encode_preview(bin_path)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_bytes(blob)
    _m, _z, w, h, total = struct.unpack_from("<HHHHI", blob, 0)
    return {
        "width": w,
        "height": h,
        "bytes": len(blob),
        "stream_bytes": total - 4,
    }
