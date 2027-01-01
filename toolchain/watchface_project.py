#!/usr/bin/env python3
"""Emit the watchface *editor project* alongside the packed container.

A packaged `.bin` is what the device installs, but it is not something a person
can open, inspect or re-export. The editor project is the other half:

    Chaos-installer/
    ├── resource.bin          packed container (same bytes as the shipped one)
    ├── description.xml       device/version metadata
    ├── capability.json       protocol/resolution capabilities
    ├── editor.config.json    theme + layer config (JsFile → the single .lua)
    ├── uidmap.map            asset name → uid
    ├── hashCode              sha256(capability, manifest, resource.bin)
    ├── preview/              three PNGs for the picker
    ├── _Lua/                 source assets (one .lua + .bin files)
    └── resources/
        ├── manifest.xml      asset list + Layout reference
        ├── _lua/_Lua/        deployed assets
        └── _preview/         preview source image

Hard constraint from the platform: a watchface carries **exactly one .lua file**;
everything else must be `.bin`. The manifest, the editor config, the uid map and
the container resource table all have to agree on that list — which is why this
is generated from one list instead of being maintained by hand in four places.

`hashCode` is exactly sha256(capability.json) + "," + sha256(manifest.xml) +
"," + sha256(resource.bin), verified against an editor-exported project.
"""

from __future__ import annotations

import hashlib
import json
import shutil
import tomllib
from pathlib import Path
from xml.sax.saxutils import escape

UID_BASE = 5_000_000
PREVIEW_NAME = "样式1亮屏预览图.png"

CAPABILITY = [
    {"name": "protocol", "type": 1, "value": ["1.8.11"]},
    {"name": "resolution", "type": 2, "value": ["XMHD03"]},
    {"name": "region", "type": 2, "value": ["CN"]},
    {"name": "packet", "type": 2, "value": ["BIN"]},
    {"name": "image_compress", "type": 3, "value": ["01"]},
    {"name": "image_fmt", "type": 3, "value": ["00000000000000001"]},
    {"name": "data_source", "type": 3},
]

EDITOR_CONFIG_TEMPLATE = {
    "themes": [
        {
            "id": "a4lmuse5l",
            "name": "样式1",
            "type": "normal",
            "children": [
                {
                    "id": "4ho9moo5k",
                    "type": "JsFile",
                    "attrs": {
                        "sourceEnabled": False,
                        "valueStart": 0,
                        "valueEnd": 0,
                        "angleStart": 0,
                        "angleEnd": 360,
                        "recolorEnable": True,
                        "x": 0,
                        "y": 0,
                        "w": 336,
                        "h": 480,
                        "rotation": 0,
                        "name": "JS/LUA程序1",
                        "showImgFormat": False,
                        "_visibility": True,
                        "_isLocked": False,
                        "temperatureUnitType": "celsius",
                        "fileRef": "layout引用",
                        "jsFilename": "",
                        "jsImgNames": [],
                    },
                }
            ],
            "bgColor": "#000000",
            "colorGroupTable": [
                {"id": "qvdbvxewc", "name": "配色1", "color": "#ffffff"}
            ],
            "preview": f"_preview/{PREVIEW_NAME}",
        }
    ],
    "i18n": {"translations": {}, "locales": []},
    "introData": {},
    "aodDisplayMode": "single",
    "formats": {},
    "dataSource": {},
    "isSlotFollowing": False,
}

DESCRIPTION = """<?xml version="1.0" encoding="utf-8"?>
<watch>
\t<shape>square</shape>
\t<name>{name}</name>
\t<deviceType>{device_type}</deviceType>
\t<version>{version}</version>
\t<size>{width}x{height}</size>
\t<author>Chaos</author>
\t<pkgName>{pkg}</pkgName>
\t<watchOS>vela</watchOS>
\t<merchantId></merchantId>
\t<introduce></introduce>
\t<_id>{pkg}</_id>
\t<imageFormat>indexed8</imageFormat>
\t<imageCompression>true</imageCompression>
\t<editorVersion>1.0.0</editorVersion>
\t<watchfaceType>normal</watchfaceType>
\t<imageArrayRamMethod>whole</imageArrayRamMethod>
\t<_recolorEnable>false</_recolorEnable>
</watch>
"""


def _manifest(title: str, pkg: str, width: int, height: int,
              lua_rel: str, bin_rels: list[str]) -> str:
    files = "\n".join(
        f'        <File fileName="{rel}" name="{rel}"/>' for rel in bin_rels
    )
    return f"""<?xml version="1.0" encoding="utf-8"?>
<Watchface name="{title}" width="{width}" height="{height}" id="{pkg}" SKU="false" compressMethod="RLEReversed" advanced="false" interactive="false" support_literal="false" editable="false">
    <Resources>
        <Image name="Image1" src="_preview/{PREVIEW_NAME}" compressMethod="RLEReversed" format="indexed8"/>
        <File fileName="{lua_rel}" name="{lua_rel}"/>
{files}
    </Resources>
    <Theme type="normal" name="样式1" bgColor="#000000" isPhotoAlbumWatchface="false" preview="@Image1">
        <Layout ref="@{lua_rel}" x="0" y="0"/>
    </Theme>
</Watchface>
"""


def _sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def build_project(
    root: Path,
    *,
    lua_name: str,
    assets: list[tuple[str, bytes]],
    resource_bin: bytes,
    preview_png: Path | None,
    title: str,
    pkg: str,
    device_type: str,
    version: str,
    width: int | None = None,
    height: int | None = None,
) -> dict:
    """Rebuild the whole editor project from one asset list.

    Everything the editor and the device care about is derived here, so the
    manifest, uid map, editor config and container cannot drift apart.
    """
    if [n for n, _ in assets if n.endswith(".lua")]:
        raise SystemExit("Error: only the entry script may be .lua; assets must be .bin, .cube or other payloads")
    if not lua_name.endswith(".lua"):
        raise SystemExit("Error: entry script must be a .lua file")
    if resource_bin[0x28:0x35] != pkg.encode("ascii") + b"\0":
        raise ValueError("Editor project ID differs from the watchface header")
    # Independent carriers supply the device ID without repeating its geometry.
    if width is None or height is None:
        if width is not None or height is not None or not device_type.isascii() or not device_type.isalnum():
            raise ValueError("Expected a device ID or both editor dimensions")
        profile = Path(__file__).resolve().parents[1] / "devices" / device_type.lower() / "device.toml"
        display = tomllib.loads(profile.read_text(encoding="utf-8"))["display"]
        width, height = display["width"], display["height"]
    title = escape(title, {'"': "&quot;"})

    root.mkdir(parents=True, exist_ok=True)
    lua_dir = root / "_Lua"
    res_lua_dir = root / "resources" / "_lua" / "_Lua"
    res_preview_dir = root / "resources" / "_preview"
    preview_dir = root / "preview"
    for d in (lua_dir, res_lua_dir, res_preview_dir, preview_dir):
        d.mkdir(parents=True, exist_ok=True)

    lua_rel = f"_lua/_Lua/{lua_name}"
    bin_rels = [f"_lua/_Lua/{n}" for n, _ in assets]

    (root / "resource.bin").write_bytes(resource_bin)

    manifest = _manifest(title, pkg, width, height, lua_rel, bin_rels)
    (root / "resources" / "manifest.xml").write_text(manifest, encoding="utf-8")

    capability = json.dumps(CAPABILITY, ensure_ascii=False, indent=1)
    (root / "capability.json").write_text(capability, encoding="utf-8")

    description = DESCRIPTION.format(name=title, device_type=device_type,
                                     version=version, width=width, height=height, pkg=pkg)
    (root / "description.xml").write_text(description, encoding="utf-8")

    config = json.loads(json.dumps(EDITOR_CONFIG_TEMPLATE))
    attrs = config["themes"][0]["children"][0]["attrs"]
    attrs["w"], attrs["h"] = width, height
    attrs["jsFilename"] = lua_rel
    attrs["jsImgNames"] = bin_rels
    (root / "editor.config.json").write_text(
        json.dumps(config, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    uid_lines = [f"{lua_rel}: {UID_BASE}"]
    uid_lines += [f"{rel}: {UID_BASE + 1 + i}" for i, rel in enumerate(bin_rels)]
    (root / "uidmap.map").write_text("\n".join(uid_lines) + "\n", encoding="utf-8")

    if preview_png and preview_png.exists():
        for name in ("preview.png", "market-preview.png", "style_1_static.png"):
            shutil.copyfile(preview_png, preview_dir / name)
        shutil.copyfile(preview_png, res_preview_dir / PREVIEW_NAME)

    hashes = ",".join([
        _sha256(root / "capability.json"),
        _sha256(root / "resources" / "manifest.xml"),
        _sha256(root / "resource.bin"),
    ])
    (root / "hashCode").write_text(hashes, encoding="utf-8")

    return {
        "root": str(root),
        "resources": [lua_rel] + bin_rels,
        "hashCode": hashes,
        "resource_bin": len(resource_bin),
    }


def copy_assets(root: Path, lua_source: Path, lua_name: str,
                assets: list[tuple[str, bytes]]) -> None:
    """Write the same bytes into both _Lua/ and resources/_lua/_Lua/.

    Clears first: a renamed entry script would otherwise leave the old file
    behind, and the editor project would carry two .lua files — which the
    platform rejects outright.
    """
    for target in (root / "_Lua", root / "resources" / "_lua" / "_Lua"):
        target.mkdir(parents=True, exist_ok=True)
        for stale in target.iterdir():
            if stale.is_file() and stale.name != ".DS_Store":
                stale.unlink()
        shutil.copyfile(lua_source, target / lua_name)
        for name, data in assets:
            (target / name).write_bytes(data)
