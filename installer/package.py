#!/usr/bin/env python3
"""Xiaomi Vela watchface .bin container packager for Chaos (Apache-2.0).

Container layout (little endian), matching what the device already consumes:

    0x000  0xA8   main header (magic 0x1234A55A at +0, preview offset at +0x20)
    0x0A8  11x8   offset/count pairs
    0x148  16     base definition record
    0x158  Nx16   resource definition records, sorted by resource index
    ...           preview payload, then resource blocks

Each resource block is: u32 (length | name_len << 24), 16 zero bytes, name,
then the payload.
"""

import struct
from pathlib import Path

WF_MAGIC = 0x1234A55A

HDR_SIZE = 0xA8
PAIR_OFF = 0xA8
BASE_OFF = 0x148
SCRIPT_OFF = 0x158
DEF_SIZE = 16
RES_TYPE_SCRIPT = 5
MAX_NAME = 0xFF
MAX_PAYLOAD = 0xFFFFFF
# Theme/style name: the Lua faces this container imitates (stock
# /system/watchface/120917385439 and the editor export) both carry `样式1`
# here. An empty field is not a valid theme, so it is never left blank.
THEME_OFF = 0x100
THEME_MAX = BASE_OFF - THEME_OFF
DEFAULT_THEME = "样式1"


def _make_def(index: int, res_type: int, offset: int, length: int) -> bytes:
    buf = bytearray(DEF_SIZE)
    struct.pack_into("<H", buf, 0, index)
    buf[3] = res_type
    struct.pack_into("<II", buf, 8, offset, length)
    return bytes(buf)


def _header(profile: dict, preview_off: int) -> bytes:
    values = profile["installer"]
    identifier = values["watchface_id"].encode("ascii")
    title = values["watchface_title"].encode("utf-8")
    theme = values.get("watchface_style", DEFAULT_THEME).encode("utf-8")
    if len(identifier) != 12 or not (identifier.isdigit() or identifier.isalpha()) or not 0 < len(title) < HDR_SIZE - 0x68:
        raise ValueError("Invalid watchface ID or title")
    if not 0 < len(theme) < THEME_MAX:
        raise ValueError("Invalid watchface theme name")
    # Keep the stock single-theme count and the target's upper header flags.
    theme_word = values.get("theme_word", 1)
    if type(theme_word) is not int or theme_word not in (1, 0x00400001):
        raise ValueError("Unsupported single-theme header")
    header = bytearray(BASE_OFF)
    struct.pack_into("<II", header, 0x00, WF_MAGIC, values["container_version"])
    for offset, value in ((0x10, values["container_flags"]), (0x14, 0x10000),
                          (0x1C, theme_word), (0x20, preview_off)):
        struct.pack_into("<I", header, offset, value)
    header[0x28:0x28 + len(identifier)] = identifier
    header[0x68:0x68 + len(title)] = title
    header[THEME_OFF:THEME_OFF + len(theme)] = theme
    return bytes(header)


def build_installer_package(
    target_id: str,
    fw_profile: dict,
    loader_path: Path,
    resources: list[tuple[str, bytes]],
    out_path: Path,
    preview_blob: bytes,
    resource_prefix: str = "_lua/_Lua/",
    entry_name: str = "loader.lua",
) -> dict:
    """Build the .bin watchface container.

    resources: (name, payload) pairs, stored under `resource_prefix`. That path
    is not cosmetic: stock watchfaces keep the Lua entry point and its images
    under `_lua/_Lua/`, and the runtime looks there.

    preview_blob: already-encoded preview image (see toolchain/preview.py).
    A PNG will not work — the slot is decoded as an image, not read as a file.
    """
    # Entry script name comes from the editor project, which ships loader.lua.
    # The platform accepts exactly one .lua and the manifest's Layout points at
    # this path, so the two must agree.
    files: list[tuple[str, bytes]] = [
        (f"{resource_prefix}{entry_name}", loader_path.read_bytes())
    ]
    files += [(f"{resource_prefix}{name}", data) for name, data in resources]

    if fw_profile.get("target_id") != target_id:
        raise ValueError("Installer profile does not match the selected target")
    if (len(preview_blob) < 20 or preview_blob[:2] != b"\x10\x04"
            or preview_blob[12:16] != bytes.fromhex("e021a55a")
            or struct.unpack_from("<I", preview_blob, 8)[0] != len(preview_blob) - 12):
        raise ValueError("Installer preview must be an encoded watchface image")
    # The +16 size word declares the decoded size ((palette + pixels) << 4 | RLE).
    # Without it the decoder reads the first RLE control bytes as a length and the
    # preview never renders, which is the fault this packer shipped before.
    width, height = struct.unpack_from("<HH", preview_blob, 4)
    size_word, = struct.unpack_from("<I", preview_blob, 16)
    if size_word & 0x0F != 1 or size_word >> 4 != 4 * 256 + width * height:
        raise ValueError("Installer preview record has a wrong size word")

    n = len(files)
    props_off = SCRIPT_OFF + n * DEF_SIZE
    preview_off = props_off + DEF_SIZE
    cursor = preview_off + len(preview_blob)

    blocks = []
    for name_str, data in files:
        name = name_str.encode("ascii")
        if len(name) > MAX_NAME:
            raise ValueError(f"Resource name too long: {name_str}")
        if len(data) > MAX_PAYLOAD:
            raise ValueError(f"Resource too large: {name_str}")
        header = struct.pack("<I", len(data) | (len(name) << 24)) + b"\x00" * 16 + name
        blocks.append((header + data, cursor))
        cursor += len(header) + len(data)

    buf = bytearray(cursor)
    # The header block runs to the base record at 0x148: the theme name lives at
    # 0x100, inside it, so it cannot be written into the 0xA8 byte main header.
    buf[:BASE_OFF] = _header(fw_profile, preview_off)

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

    buf[BASE_OFF:BASE_OFF + DEF_SIZE] = _make_def(0, 0, props_off, DEF_SIZE)
    for i, (block, off) in enumerate(blocks):
        buf[SCRIPT_OFF + i * DEF_SIZE:SCRIPT_OFF + (i + 1) * DEF_SIZE] = _make_def(
            i, RES_TYPE_SCRIPT, off, len(block)
        )

    struct.pack_into("<H", buf, props_off, 0)
    buf[props_off + 2] = 0
    buf[props_off + 3] = RES_TYPE_SCRIPT

    buf[preview_off:preview_off + len(preview_blob)] = preview_blob
    for block, off in blocks:
        buf[off:off + len(block)] = block

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_bytes(buf)
    return {
        "resources": [name for name, _ in files],
        "preview_bytes": len(preview_blob),
        "total_bytes": len(buf),
    }
