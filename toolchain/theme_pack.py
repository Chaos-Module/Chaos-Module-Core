"""Build standalone P67 theme deliveries without embedding any native module."""

import argparse
import hashlib
import io
import json
import struct
import tempfile
import tomllib
import zlib
from pathlib import Path

from build import render_firmware_check, watchface_component, watchface_helper, watchface_identity
from installer.package import build_installer_package

from . import theme_icons as icons
from .legacy_theme import resource
from .preview import write_preview

ROOT = Path(__file__).resolve().parents[1]
TARGET = "p67-3.101.043"
TARGETS = (TARGET, "p67-4.103.053")


def theme_profile(target):
    if target not in TARGETS:
        raise ValueError("unsupported P67 theme target")
    profile = tomllib.loads((ROOT / "firmwares" / target / "profile.toml").read_text(encoding="utf8"))
    if (profile.get("schema") != 1 or profile.get("target_id") != target
            or profile.get("device_id") != "p67" or "p67-" + profile["firmware_version"] != target):
        raise ValueError("incorrect P67 theme identity")
    return profile


def theme_gate(target):
    if target != TARGETS:
        profile = theme_profile(target)
        version = profile["firmware_version"]
        check = render_firmware_check(profile["device_id"], version, theme=True)
        if check == "false":
            raise ValueError("missing P67 theme build identity")
        return profile, json.dumps(version), check
    # Only ordinary font/icon payloads share a container. A common display
    # format never implies that native modules are interchangeable.
    profiles = [theme_profile(t) for t in TARGETS]
    headers = {(p["ui_abi"], p["installer"]["container_flags"], p["installer"]["watchface_style"],
                p["installer"].get("theme_word", 1)) for p in profiles}
    if len(headers) != 1:
        raise ValueError("incompatible P67 watchface formats")
    rows = []
    for profile in profiles:
        version = profile["firmware_version"]
        fields = watchface_identity(profile["device_id"], version, theme=True)
        if not fields:
            raise ValueError("missing P67 theme build identity")
        build_id, key = fields
        rows.append(f'[{json.dumps(version)}]={{build={json.dumps(build_id)},property={json.dumps(key)}}}')
    header = max(profiles, key=lambda p: p["installer"]["container_version"])
    check = f"(function()\n  local read = {watchface_helper('identity')}\n  return function() return read(TARGET_FIRMWARE) end\nend)()"
    return header, "{\n" + ",\n".join(rows) + "\n}", check


def font(path):
    from fontTools.ttLib import TTFont

    data = resource(path, "font")
    if len(data) < 12:
        raise ValueError("invalid font size")
    if data[:4] not in (b"OTTO", b"true", b"\x00\x01\x00\x00"):
        raise ValueError("one non-collection SFNT font required")
    with TTFont(io.BytesIO(data), lazy=False) as tt:
        if not tt.getBestCmap() or not {"head", "maxp", "hhea", "hmtx"} <= set(
            tt.keys()
        ):
            raise ValueError("missing character map or metrics")
        if not any(k in tt for k in ("glyf", "CFF ", "CFF2")):
            raise ValueError("no outlines")
        for record in tt.reader.tables.values():
            if record.offset + record.length > len(data):
                raise ValueError("truncated font table")
    return data


def icon_files(source):
    if source.is_dir():
        entries, _ = icons.collect(source)
    else:
        entries = icons.decode_cipk(resource(source, "icons"))
    files = dict(entries)
    desktop, rules = icons.mapping()
    allowed = set(desktop) | rules
    mask = 0
    for name, data in entries:
        if name.endswith("_anim.bin"):
            key = name[:-9]
            if key not in desktop or key + ".bin" not in files:
                raise ValueError("animation requires a matching launcher poster")
            icons.validate_animation(data)
            mask |= 1 << desktop.index(key)
        elif name != "animations.bin":
            if name[:-4] not in allowed:
                raise ValueError("unknown icon " + name)
            icons.validate_static(data, name[:-4] + "_anim.bin" in files)
    manifest = struct.pack("<4s4HQ", b"CIA1", 96, 96, 38, 0, mask)
    if (
        not files.keys() - {"animations.bin"}
        or files.get("animations.bin", manifest) != manifest
    ):
        raise ValueError("invalid animation manifest or empty icon pack")
    if mask and "animations.bin" not in files:
        entries.append(("animations.bin", manifest))
    return entries


def _prepare(kind, name, source, target):
    profile, versions, check = theme_gate(target)
    if kind not in ("font", "icons") or not (1 <= len(name.encode()) <= 12):
        raise ValueError("select font/icons and a 1–12 byte name")
    if (
        name != name.strip()
        or not name.isprintable()
        or (kind == "icons" and not name.isascii())
    ):
        raise ValueError("invalid name")
    entries = [("font.ttf", font(source))] if kind == "font" else icon_files(source)
    body = entries[0][1] if kind == "font" else icons.encode_cipk(entries)
    if len(body) > 32 * 1024 * 1024:
        raise ValueError("resource exceeds 32 MiB")
    # Only validated flat file names reach the Lua table. Encode the label as
    # decimal UTF-8 bytes so that quotes, slashes and Lua escapes stay inert.
    script = (ROOT / "loader/watchface/theme.lua").read_text(encoding="utf8")
    if script.count("@FIRMWARE_CHECK@") != 1 or script.count("@TARGET_FIRMWARE@") != 1:
        raise ValueError("missing or duplicate theme identity check")
    if script.count("@CLICK@") != 1:
        raise ValueError("missing or duplicate theme click binding")
    script = script.replace("@CLICK@", watchface_component("click"))
    script = script.replace("@TARGET_FIRMWARE@", versions).replace("@FIRMWARE_CHECK@", check)
    rows = [
        f'{{"{key}",{len(data)},{zlib.adler32(data) & 65535},{zlib.adler32(data) >> 16}}}'
        for key, data in entries
    ]
    script = (
        script.replace("@KIND@", kind)
        .replace("@SHORT_NAME@", "".join(f"\\{b:03d}" for b in name.encode()))
        .replace("@ENTRIES@", ",\n".join(rows))
    )
    return profile, script, body


def delivery(kind, name, source, *, target=TARGET):
    _, script, body = _prepare(kind, name, source, target)
    return script, body


def build(kind, name, source, output, raw=None, *, target=TARGET):
    profile, script, payload = _prepare(kind, name, source, target)
    # A separate numeric ID keeps each delivery independent of the Core installer.
    digest = hashlib.sha256(script.encode() + payload).digest()
    profile["installer"].update(
        watchface_id=("83" if kind == "font" else "84")
        + f"{int.from_bytes(digest[:5], 'little') % 10**10:010d}",
        watchface_title=name,
    )
    if raw is not None and kind != "icons":
        raise ValueError("--cipk requires icons")
    with tempfile.TemporaryDirectory() as tmp:
        lua, preview = Path(tmp) / "theme.lua", Path(tmp) / "preview.bin"
        lua.write_text(script, encoding="utf8", newline="\n")
        write_preview(ROOT / "loader/watchface/assets/loader_main.bin", preview)
        output.parent.mkdir(parents=True, exist_ok=True)
        build_installer_package(
            profile["target_id"],
            profile,
            lua,
            [("font.ttf" if kind == "font" else "pack.bin", payload)],
            output,
            preview.read_bytes(),
        )
    if raw:
        raw.write_bytes(payload)
    print(name, output, hashlib.sha256(output.read_bytes()).hexdigest())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument("--target", choices=TARGETS, default=TARGET)
    selection.add_argument("--universal", action="store_const", const=TARGETS, dest="target",
                           help="one resource-only watchface for both exact P67 releases")
    parser.add_argument("kind", choices=["font", "icons"])
    parser.add_argument("name")
    parser.add_argument(
        "source", type=Path, help="TTF/OTF, CIPK, an old Chaos delivery .bin or a flat icon directory"
    )
    parser.add_argument("output", type=Path)
    parser.add_argument("--cipk", dest="raw", type=Path)
    build(**vars(parser.parse_args()))
