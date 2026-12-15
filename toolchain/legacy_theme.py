# SPDX-License-Identifier: Apache-2.0
"""Recover only data from a single-style legacy Chaos resource watchface."""

import struct
from pathlib import Path

from installer.package import DEF_SIZE, PAIR_OFF, RES_TYPE_SCRIPT, SCRIPT_OFF, WF_MAGIC

MAX_CONTAINER = 32 * 1024 * 1024
PAYLOAD = {"font": b"_lua/fontpack/font.ttf", "icons": b"_lua/iconpack/pack.bin"}


def resource(source: Path, kind: str) -> bytes:
    """Accept bare data, or one exact resource from a bounded watchface table.

    Neither script text nor auxiliary native code is executed or republished.
    The caller still validates the SFNT/CIPK payload and supplies its own label.
    """
    with source.open("rb") as stream:
        data = stream.read(MAX_CONTAINER + 1)
    if not 4 <= len(data) <= MAX_CONTAINER:
        raise ValueError("invalid theme input size")
    if int.from_bytes(data[:4], "little") != WF_MAGIC:
        return data
    if len(data) < SCRIPT_OFF or struct.unpack_from("<I", data, 28)[0] != 1:
        raise ValueError("expected a single-style legacy watchface")
    count, table = struct.unpack_from("<II", data, PAIR_OFF + 6 * 8)
    end = SCRIPT_OFF + (count + 1) * DEF_SIZE
    if not 1 <= count <= 64 or table != SCRIPT_OFF or end > len(data):
        raise ValueError("invalid theme resource table")
    result = None
    seen = set()
    for i in range(count):
        index, tag, start, size = struct.unpack_from(
            "<H1xB4xII", data, table + DEF_SIZE * i
        )
        if (index != i or tag != RES_TYPE_SCRIPT or size < 22
                or start < end or start + size > len(data)):
            raise ValueError("invalid or overlapping watchface record")
        end = start + size
        desc = struct.unpack_from("<I", data, start)[0]
        length, n = desc & 0xFFFFFF, desc >> 24
        name = data[start + 20:start + 20 + n]
        if not n or not length or size != 20 + n + length or name in seen:
            raise ValueError("duplicate or malformed watchface resource")
        seen.add(name)
        if name in PAYLOAD.values():
            if name != PAYLOAD[kind] or result is not None:
                raise ValueError("theme type mismatch")
            result = data[end - length:end]
    if result is None or end != len(data):
        raise ValueError("missing legacy theme resource or trailing data")
    return result
