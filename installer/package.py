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

# Container version. Every stock watchface in the p67 romfs reports between
# 0x0001000D and 0x0001002D, and the editor-exported Chaos-installer project
# reports 0x00010100. 0x00010000 — the value inherited from the old Chaos
# installer — is below all of them, which is why the result behaved wrongly on
# device while still being accepted enough to list.
WF_VERSION = 0x00010000
HDR_SIZE = 0xA8
PAIR_OFF = 0xA8
PAIR_COUNT = 11
BASE_OFF = 0x148
SCRIPT_OFF = 0x158
DEF_SIZE = 16
RES_TYPE_SCRIPT = 5
MAX_NAME = 0xFF
MAX_PAYLOAD = 0xFFFFFF


def _pad(data: bytes, length: int) -> bytes:
    return data[:length].ljust(length, b"\x00")


def _make_def(index: int, res_type: int, offset: int, length: int) -> bytes:
    buf = bytearray(DEF_SIZE)
    struct.pack_into("<H", buf, 0, index)
    buf[3] = res_type
    struct.pack_into("<II", buf, 8, offset, length)
    return bytes(buf)


def _minimal_preview(width: int = 336, height: int = 480) -> bytes:
    """Preview header with no image payload (flags=0, w, h, 0)."""
    return struct.pack("<IHHI", 0, width, height, 0)


# Editor-exported reference container. The build copies its header verbatim —
# including the fields this packer never had right (the +0x68 name, the +0x100
# style name) — and its preview image. Only the resource table and payloads are
# ours.
TEMPLATE_BIN = Path(__file__).resolve().parent.parent / (
    "Research/Chaos-Module/installer/chaos-install/Chaos-Build-261016-125616.bin")
TEMPLATE_PREVIEW_OFF = 0x1A8


def template_parts() -> tuple[bytes, bytes]:
    """Return (header 0..0x148, preview bytes) from the reference container."""
    d = TEMPLATE_BIN.read_bytes()
    first_res = struct.unpack_from("<I", d, 0x158 + 8)[0]
    return d[:0x148], d[TEMPLATE_PREVIEW_OFF:first_res]


def build_installer_package(
    target_id: str,
    fw_profile: dict,
    loader_path: Path,
    resources: list[tuple[str, bytes]],
    out_path: Path,
    preview_blob: bytes | None = None,
    resource_prefix: str = "_lua/_Lua/",
    entry_name: str = "loader.lua",
    wf_id: bytes = b"979820260926",
    style_name: str = "Chaos",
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

    # Header and preview image both come from the editor export; the resource
    # table and payloads below are ours.
    head, preview = template_parts()

    n = len(files)
    props_off = SCRIPT_OFF + n * DEF_SIZE
    preview_off = props_off + DEF_SIZE
    cursor = preview_off + len(preview)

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
    # The header is copied verbatim from the editor-exported container. Every
    # field this packer used to invent here — version, the +0x10 format flag,
    # the +0x68 name, the +0x100 style name — was a guess, and the guesses are
    # exactly what kept the watchface from loading properly on device.
    buf[0:0x148] = head
    # Offsets that depend on *our* resource count get patched over the template:
    # the preview slot moved because the resource table grew.
    struct.pack_into("<I", buf, 0x20, preview_off)

    buf[preview_off:preview_off + len(preview)] = preview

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

    buf[preview_off:preview_off + len(preview)] = preview
    for block, off in blocks:
        buf[off:off + len(block)] = block

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_bytes(buf)
    return {
        "resources": [name for name, _ in files],
        "preview_bytes": len(preview),
        "total_bytes": len(buf),
    }
