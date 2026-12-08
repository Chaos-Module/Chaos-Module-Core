#!/usr/bin/env python3
"""Watchface preview image encoding (Apache-2.0).

The container's preview slot does not hold a PNG. It holds a small header plus
a Vela private image record:

    offset 0    u16  format 0x0410   (constant across stock watchfaces)
    offset 2    u16  0
    offset 4    u16  width
    offset 6    u16  height
    offset 8    u32  length of everything after this header
    offset 12   4B   RLE marker e0 21 a5 5a
    offset 16    u32 (uncompressed_length << 4) | 1     flag 1 = RLE
    offset 20   ...  LVGL I8 body: palette (BGRA, 4*256) + RLE rows

The +16 size word is what makes the record decodable: without it the decoder
reads the first RLE control bytes as a length. Every stock face and every
community icon-pack installer on the p67 firmware carries it, so the encoder
derives it from the LVGL bin's own uncompressed size.
"""

from __future__ import annotations

import struct
from pathlib import Path

PREVIEW_MAGIC = 0x0410
RLE_MARK = bytes.fromhex("e021a55a")
HEADER_LEN = 12
RECORD_HEAD_LEN = 4 + 4  # marker + size word
RLE_FLAG = 1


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

    method, csize, dsize = struct.unpack_from("<III", blob, 12)
    if method != 1:
        raise ValueError(f"{bin_path}: unsupported compression method {method}")

    # The uncompressed body is the 1 KiB palette followed by one index per pixel.
    palette = 4 * 256
    if dsize != palette + width * height:
        raise ValueError(f"{bin_path}: unexpected I8 payload size {dsize}")

    stream = blob[24:24 + csize]
    body_len = RECORD_HEAD_LEN + len(stream)
    head = struct.pack("<HHHHI", PREVIEW_MAGIC, 0, width, height, body_len)
    return head + RLE_MARK + struct.pack("<I", (dsize << 4) | RLE_FLAG) + stream


def decode_preview(blob: bytes, offset: int) -> tuple[int, int, bytes]:
    """Decode the preview record at `offset`, the way the device does.

    Returns (width, height, indices) where `indices` is the palette followed by
    one index per pixel. Raises ValueError when the record or its RLE stream is
    not self-consistent, which is the check the fixword exists for.
    """
    if len(blob) < offset + HEADER_LEN + RECORD_HEAD_LEN:
        raise ValueError("preview record is truncated")
    _format, _zero, width, height, length = struct.unpack_from("<HHHHI", blob, offset)
    if blob[offset + HEADER_LEN:offset + HEADER_LEN + 4] != RLE_MARK:
        raise ValueError("preview record has no RLE marker")
    total = length - RECORD_HEAD_LEN
    if total <= 0 or offset + HEADER_LEN + length > len(blob):
        raise ValueError("preview record length disagrees with the container")
    size_word, = struct.unpack_from("<I", blob, offset + HEADER_LEN + 4)
    if size_word & 0x0F != RLE_FLAG:
        raise ValueError("preview record is not RLE compressed")
    expected = 4 * 256 + width * height
    if size_word >> 4 != expected:
        raise ValueError(f"preview record claims {size_word >> 4} bytes, expected {expected}")
    body = blob[offset + HEADER_LEN + RECORD_HEAD_LEN:offset + HEADER_LEN + length]
    out = bytearray()
    index = 0
    while index < len(body) and len(out) < expected:
        control = body[index]
        run = control & 0x7F
        index += 1
        if control & 0x80:
            if index + run > len(body):
                raise ValueError("preview literal run runs past the record")
            out += body[index:index + run]
            index += run
        elif run:
            if index >= len(body):
                raise ValueError("preview repeat run runs past the record")
            out += bytes((body[index],)) * run
            index += 1
    if len(out) != expected:
        raise ValueError(f"preview decodes to {len(out)} of {expected} bytes")
    if index != len(body):
        raise ValueError(f"preview left {len(body) - index} undecoded bytes")
    return width, height, bytes(out)


def write_preview(bin_path: Path, out_path: Path) -> dict:
    blob = encode_preview(bin_path)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_bytes(blob)
    _m, _z, w, h, total = struct.unpack_from("<HHHHI", blob, 0)
    size_word, = struct.unpack_from("<I", blob, HEADER_LEN + 4)
    return {
        "width": w,
        "height": h,
        "bytes": len(blob),
        "stream_bytes": total - RECORD_HEAD_LEN,
        "image_bytes": size_word >> 4,
    }
