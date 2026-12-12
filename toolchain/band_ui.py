"""Build a standalone, UI-only Vela watchface. No native loader or firmware payload."""
from __future__ import annotations

import hashlib
import json
import struct
import tomllib
import zipfile
from io import BytesIO
from pathlib import Path

from installer.package import build_installer_package
from toolchain.imagegen import decode_for_verify, encode_i8
from toolchain.preview import decode_preview, encode_preview


def digest(data):
    return hashlib.sha256(data).hexdigest()


def verify_ota(ota: Path, profile: dict) -> None:
    if digest(ota.read_bytes()) != profile["ota_sha256"]:
        raise ValueError("Wrong full firmware package for the UI target")
    with zipfile.ZipFile(ota) as archive:
        metadata = json.loads(archive.read("ota.json"))
        ap = archive.read("vela_ap.bin")
        if (metadata["magic_string"] != profile["device_id"]
                or metadata["sw_version"] != profile["firmware_version"]
                or metadata["firmware_type"] != "all"
                or archive.read("version").strip() != b"res.version=" + profile["firmware_version"].encode()
                or len(ap) != profile["ap_size_bytes"] or digest(ap) != profile["ap_sha256"]):
            raise ValueError("Device, version or AP does not match the UI target")


def render(svg, size=None):
    from PIL import Image
    import resvg_py
    image = Image.open(BytesIO(resvg_py.svg_to_bytes(svg_path=str(svg)))).convert("RGBA")
    if not image.getbbox():
        raise ValueError(f"Empty artwork: {svg.name}")
    if size:
        image = image.resize(size, Image.Resampling.LANCZOS)
    return image


def encode(image):
    from PIL import Image
    rgba = image.quantize(256, method=Image.Quantize.FASTOCTREE).convert("RGBA").tobytes()
    data, _ = encode_i8(rgba, *image.size)
    if decode_for_verify(data) != (rgba, *image.size):
        raise ValueError("UI image failed round-trip verification")
    return data


def gradient(width):
    from PIL import Image
    stops = [(0, 1), (.47, 1), (.70, .96), (.84, .68), (1, 0)]
    mask = Image.new("RGBA", (width, 94))
    for y in range(94):
        x = (y + .5) / 94
        for (a, start), (b, end) in zip(stops, stops[1:]):
            if x <= b:
                opacity = start + (end - start) * (x - a) / (b - a)
                mask.paste((0, 0, 0, round(255 * opacity)), (0, y, width, y + 1))
                break
    return mask


def build(root: Path, target: str, ota: Path) -> Path:
    fw = tomllib.loads((root / "firmwares" / target / "ui.toml").read_text("utf-8"))
    device = tomllib.loads((root / "devices" / fw["device_id"] / "device.toml").read_text("utf-8"))
    if (target != fw["target_id"] or device["device_id"] != fw["device_id"]
            or device["loader"]["family"] != "watchface-lua-ui"):
        raise ValueError("Incompatible UI profile")
    verify_ota(ota, fw)
    display = device["display"]
    library = root / "modules/Chaos-UI-Components"
    src = library / "assets/band"
    dist = root / "dist" / target
    work = root / "build" / target
    pack = work / "payload"
    pack.mkdir(parents=True, exist_ok=True)
    profile = ", ".join(f"{k}={json.dumps(v)}" for k, v in display.items())
    script = [f"local profile = {{{profile}}}"]
    for key, source in [("Motion", library / "lua/control_motion.lua"),
                        ("Band", library / "lua/band.lua"),
                        ("Pages", root / "presentation/band/pages.lua")]:
        script.append(f"local {key} = (function()\n{source.read_text('utf-8')}\nend)()")
    script.append((root / "presentation/band/main.lua").read_text("utf-8"))
    loader = pack / "loader.lua"
    loader.write_bytes(("\n".join(script)).encode())
    artwork = {file.stem: render(file) for file in sorted(src.glob("*.svg")) if file.stem != "screen"}
    artwork["fade"] = gradient(display["width"])
    for key in ("back", "more", "collapse", "refresh", "delete"):
        if artwork[key].size != (display["capWidth"], display["capHeight"]):
            raise ValueError("Unexpected capsule size")
    resources = []
    for key, image in artwork.items():
        data = encode(image)
        name = key + ".bin"
        (pack / name).write_bytes(data)
        resources.append((name, data))

    # Use the project icon, never a frame capture or a system watchface.
    from PIL import Image
    settings = fw["installer"]
    shape = render(src / "screen.svg")
    if shape.size != (display["width"], display["height"]):
        raise ValueError("Incorrect display contour")
    mark, width, height = decode_for_verify((root / "loader/watchface/assets/chaos_icon.bin").read_bytes())
    logo = Image.frombytes("RGBA", (width, height), mark)
    shape.alpha_composite(logo, ((shape.width-width)//2, (shape.height-height)//2))
    thumb = shape.resize((settings["preview_width"], settings["preview_height"]), Image.Resampling.LANCZOS)
    preview = work / "preview.bin"
    preview.write_bytes(encode(thumb))
    out = dist / "chaos-ui.bin"
    report = build_installer_package(target, fw, loader, resources, out, encode_preview(preview))
    package = out.read_bytes()
    if decode_preview(package, struct.unpack_from("<I", package, 32)[0])[:2] != thumb.size:
        raise ValueError("Unexpected preview size")
    report.update(target=target, display=display, sha256=digest(package), ota_sha256=fw["ota_sha256"],
                  ap_sha256=fw["ap_sha256"], native=False, mode="watchface-lua-ui",
                  files={name: digest(data) for name, data in [("loader.lua", loader.read_bytes()), *resources]})
    (dist / "ui-report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2)+"\n", "utf-8")
    return out
