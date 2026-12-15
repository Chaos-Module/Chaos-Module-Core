# SPDX-License-Identifier: Apache-2.0
# Original Chaos authors. Reused by permission, WenHuaYiYang/Chaos-Module
# b2dcd6b9315552d5becce52a2181cc322f8f9a51 tools/build_icon_pack.py (CIPK codec and collector)
import re
import struct
from pathlib import Path

from PIL import Image

from . import theme_gif as gif
from .theme_gif import encode_icon, render_icon

ROOT = Path(__file__).resolve().parents[1]
MAX_ANIMATION = 1024 * 1024
MAX_STATIC = 512 * 1024
MAX_FILES = 256
NAME = re.compile(r"[A-Za-z0-9_]+\.bin\Z", re.ASCII)


def mapping():
    mapping = (ROOT / "core/src/platform/p67_display/theme/mapping.rs").read_text(
        encoding="utf8"
    )
    head, rules = mapping.split("pub const RULES:")
    desktop = re.findall(r'b"([a-z0-9_]+)"', head)
    ui = set(re.findall(r'b"([a-zA-Z0-9_]+)"', rules))
    if len(set(desktop)) != 38 or len(desktop) != 38 or not ui:
        raise ValueError("mapping ABI changed")
    return desktop, ui


def validate_animation(data):
    if len(data) < 1084 or len(data) > MAX_ANIMATION:
        raise ValueError("animation must fit within 1 MiB")
    magic, w, h, count, reserved, cycle, plays, table, payload, digest = (
        gif.HEADER.unpack_from(data)
    )
    if (magic, w, h, reserved) != (b"DGF1", 96, 96, 0) or not 1 <= count <= 256:
        raise ValueError("invalid 96px DGF1 header")
    if table != 1084 or payload != table + count * 12 or payload > len(data):
        raise ValueError("invalid frame table")
    end = payload
    total = 0
    for frame in range(count):
        delay, start, size = struct.unpack_from("<III", data, table + frame * 12)
        if (
            not 1 <= delay <= 60000
            or start != end
            or not 1 <= size <= 96 * 96 * 2
            or start + size > len(data)
        ):
            raise ValueError("invalid frame record")
        total += delay
        end = start + size
        encoded = data[start:end]
        at = 0
        written = 0
        while at < len(encoded):
            tag = encoded[at]
            at += 1
            n = (tag & 127) + 1
            at += 1 if tag & 128 else n
            written += n
            if at > len(encoded) or written > 96 * 96:
                raise ValueError("invalid frame compression")
        if written != 96 * 96:
            raise ValueError("incomplete frame")
    if end != len(data) or total != cycle:
        raise ValueError("invalid cycle or trailing data")
    return {"frames": count, "cycle_ms": cycle, "plays": plays, "sha256": digest.hex()}


def validate_static(data, animated=False):
    if not 12 < len(data) <= MAX_STATIC or data[0] != 0x19:
        raise ValueError("invalid native static image")
    w, h, stride = struct.unpack_from("<HHI", data, 4)
    if not 1 <= w <= 512 or not 1 <= h <= 512:
        raise ValueError("invalid image dimensions")
    if animated and (w, h) != (96, 96):
        raise ValueError("animated poster must also be 96x96")
    rle = data[1:4] == b"\x0a\x08\x00"
    if data[1] not in (15, 16, 10) or (not rle and data[2:4] != bytes(2)):
        raise ValueError("unsupported static format")
    minimum = w * ({15: 3, 16: 4, 10: 1}[data[1]])
    palette = 1024 if data[1] == 10 else 0
    expected = palette + stride * h
    if not minimum <= stride <= minimum + 64 or expected > MAX_STATIC - 12:
        raise ValueError("invalid image stride")
    if rle:
        if len(data) < 24 or struct.unpack_from("<III", data, 12) != (
            1, len(data) - 24, expected
        ):
            raise ValueError("invalid I8 compression header")
        at = 24
        remaining = expected
        while at < len(data):
            tag = data[at]
            count = tag & 127
            at += 1 + (count if tag & 128 else 1)
            if not count or at > len(data) or count > remaining:
                raise ValueError("invalid I8 run")
            remaining -= count
        if remaining:
            raise ValueError("incomplete I8 image")
    elif len(data) != 12 + expected:
        raise ValueError("invalid native pixels/stride")
    return w, h


def encode_cipk(entries):
    if not 1 <= len(entries) <= MAX_FILES:
        raise ValueError("CIPK requires 1..256 files")
    seen = set()
    result = bytearray(b"CIPK" + struct.pack("<I", len(entries)))
    for name, data in entries:
        if not NAME.fullmatch(name) or len(name) > 64 or name in seen:
            raise ValueError("invalid or duplicate flat filename: " + name)
        seen.add(name)
        limit = MAX_ANIMATION if name.endswith("_anim.bin") else MAX_STATIC
        if not 1 <= len(data) <= limit:
            raise ValueError("invalid file length: " + name)
        encoded = name.encode("ascii")
        result.extend(struct.pack("<IB", len(data), len(encoded)) + encoded + data)
    return bytes(result)


def decode_cipk(data):
    if len(data) < 8 or data[:4] != b"CIPK":
        raise ValueError("invalid CIPK magic")
    count = struct.unpack_from("<I", data, 4)[0]
    if not 1 <= count <= MAX_FILES:
        raise ValueError("invalid CIPK count")
    at = 8
    entries = []
    seen = set()
    for _ in range(count):
        if at + 5 > len(data):
            raise ValueError("truncated CIPK record")
        size, n = struct.unpack_from("<IB", data, at)
        at += 5
        if not 1 <= n <= 64 or at + n + size > len(data):
            raise ValueError("truncated CIPK name/data")
        name = data[at : at + n].decode("ascii")
        at += n
        limit = MAX_ANIMATION if name.endswith("_anim.bin") else MAX_STATIC
        if not NAME.fullmatch(name) or name in seen or not 1 <= size <= limit:
            raise ValueError("invalid CIPK record")
        seen.add(name)
        entries.append((name, data[at : at + size]))
        at += size
    if at != len(data):
        raise ValueError("trailing CIPK data")
    return entries


def collect(assets):
    stems, ui = mapping()
    allowed = set(stems) | ui
    posters = {}
    animations = {}
    details = {}
    explicit_posters = set()
    files = sorted(Path(assets).iterdir())
    for path in files:
        if path.is_dir():
            raise ValueError("asset directory must be flat: " + path.name)
        if path.name.startswith("."):
            continue
        if path.suffix.lower() == ".bin" and path.stem.endswith("_anim"):
            stem = path.stem[:-5]
            if stem not in stems:
                raise ValueError("only launcher icons support animations: " + stem)
            if stem in animations:
                raise ValueError("duplicate animation: " + stem)
            animations[stem] = path.read_bytes()
            details[stem] = validate_animation(animations[stem])
            continue
        stem = path.stem
        if stem not in allowed:
            raise ValueError("unknown asset stem: " + stem)
        if path.suffix.lower() == ".gif":
            if stem not in stems:
                raise ValueError("system UI resources require static .bin: " + stem)
            if stem in animations:
                raise ValueError("duplicate animation: " + stem)
            animations[stem] = gif.convert(path)
            details[stem] = validate_animation(animations[stem])
            if stem not in posters:
                with Image.open(path) as image:
                    posters[stem] = encode_icon(render_icon(image, 96))
        elif path.suffix.lower() == ".png":
            if stem not in stems:
                raise ValueError("system UI resources require native .bin: " + stem)
            if stem in explicit_posters:
                raise ValueError("duplicate static poster: " + stem)
            explicit_posters.add(stem)
            with Image.open(path) as image:
                posters[stem] = encode_icon(render_icon(image, 96))
        elif path.suffix.lower() == ".bin":
            if stem in explicit_posters:
                raise ValueError("duplicate static poster: " + stem)
            explicit_posters.add(stem)
            posters[stem] = path.read_bytes()
        else:
            raise ValueError("unsupported asset: " + path.name)
    for stem, data in animations.items():
        if stem not in posters:
            raise ValueError("animation needs a static poster: " + stem)
    entries = []
    for stem, data in sorted(posters.items()):
        validate_static(data, stem in animations)
        entries.append((stem + ".bin", data))
    mask = 0
    for stem, data in sorted(animations.items()):
        mask |= 1 << stems.index(stem)
        entries.append((stem + "_anim.bin", data))
    if not entries:
        raise ValueError("no icon assets")
    entries.append(
        ("animations.bin", struct.pack("<4s4HQ", b"CIA1", 96, 96, 38, 0, mask))
    )
    return entries, details
