#!/usr/bin/env python3
"""Xiaomi Vela watchface .bin container packager for Chaos (Apache-2.0)."""

import struct
from pathlib import Path

WF_MAGIC = 0x1234A55A
HDR_SIZE = 0xA8
PAIR_OFF = 0xA8
PAIR_COUNT = 11
BASE_OFF = 0x148
SCRIPT_OFF = 0x158
DEF_SIZE = 16
RES_TYPE_SCRIPT = 5


def _pad(data: bytes, length: int) -> bytes:
    return data[:length].ljust(length, b"\x00")


def _make_def(index: int, res_type: int, offset: int, length: int) -> bytes:
    buf = bytearray(DEF_SIZE)
    struct.pack_into("<H", buf, 0, index)
    buf[3] = res_type
    struct.pack_into("<II", buf, 8, offset, length)
    return bytes(buf)


def _minimal_preview(width: int = 336, height: int = 480) -> bytes:
    # Minimal 12-byte preview header (flags=0, width, height, 0)
    return struct.pack("<IHH I", 0, width, height, 0)


def build_installer_package(
    target_id: str,
    fw_profile: dict,
    loader_path: Path,
    ko_path: Path,
    out_path: Path,
) -> None:
    files = [
        ("loader.lua", loader_path.read_bytes()),
        ("chaos_core.ko", ko_path.read_bytes()),
    ]
    preview = _minimal_preview()

    n = len(files)
    props_off = SCRIPT_OFF + n * DEF_SIZE
    preview_off = props_off + DEF_SIZE
    cursor = preview_off + len(preview)

    blocks = []
    for name_str, data in files:
        name = name_str.encode("ascii")
        if len(name) > 0xFF:
            raise ValueError(f"Resource name too long: {name_str}")
        if len(data) > 0xFFFFFF:
            raise ValueError(f"Resource too large: {name_str}")
        header = struct.pack("<I", len(data) | (len(name) << 24)) + b"\x00" * 16 + name
        block = header + data
        blocks.append((block, cursor))
        cursor += len(block)

    buf = bytearray(cursor)
    version_u32 = 0x00010000  # 0.1.0
    struct.pack_into("<II", buf, 0, WF_MAGIC, version_u32)
    struct.pack_into("<I", buf, 0x10, 0x00000800)
    struct.pack_into("<I", buf, 0x14, 0x00010000)
    struct.pack_into("<HH", buf, 0x1C, 1, 0)
    struct.pack_into("<I", buf, 0x20, preview_off)

    wf_id = f"chaos-{target_id}".encode("ascii")
    buf[0x28:0x34] = _pad(wf_id, 12)
    buf[0x68:0xA4] = _pad(b"Chaos Loader", 60)
    buf[0x100:0x148] = _pad(b"Chaos Loader", 72)

    pairs = [
        (0x80000000, preview_off),
        (1, BASE_OFF),
        (0, SCRIPT_OFF),
        (0, SCRIPT_OFF),
        (0, SCRIPT_OFF),
        (0, SCRIPT_OFF),
        (n, SCRIPT_OFF),
        (0, props_off),
        (0, props_off),
        (0, props_off),
        (0, props_off),
    ]
    for i, (cnt, off) in enumerate(pairs):
        struct.pack_into("<II", buf, PAIR_OFF + i * 8, cnt, off)

    buf[BASE_OFF : BASE_OFF + DEF_SIZE] = _make_def(0, 0, props_off, DEF_SIZE)
    for i, (block, off) in enumerate(blocks):
        buf[SCRIPT_OFF + i * DEF_SIZE : SCRIPT_OFF + (i + 1) * DEF_SIZE] = _make_def(
            i, RES_TYPE_SCRIPT, off, len(block)
        )

    struct.pack_into("<H", buf, props_off, 0)
    buf[props_off + 2] = 0
    buf[props_off + 3] = RES_TYPE_SCRIPT

    buf[preview_off : preview_off + len(preview)] = preview
    for block, off in blocks:
        buf[off : off + len(block)] = block

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_bytes(buf)
