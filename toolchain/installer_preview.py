"""Build a UI-only installer preview against the selected full OTA."""
import hashlib
import json
from pathlib import Path
import struct
import tomllib
import zipfile

from installer.package import build_installer_package
from toolchain.preview import decode_preview, encode_preview


def verify_firmware(ota, profile):
    with ota.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != profile["ota_sha256"]:
            raise ValueError("Wrong full OTA for selected target")
        with zipfile.ZipFile(stream) as archive:
            ap = archive.read("vela_ap.bin")
    cells = profile["boot_identity"]
    model = "miwear.watch." + profile["device_id"]
    marker = model.encode() + b"\0"
    build_prefix = b"REV_INFO="
    if profile.get("native_layout") == "p67_v4":
        # This AP has a multi-region model table, not a NUL-terminated
        # model string. Only the two pinned hashes identify the image.
        if (profile.get("ota_model") != model + "cn"
                or cells.get("build_property") != "ro.build.id"
                or cells.get("match_build") is not True or cells.get("terminator") != "lf"
                or cells["readable_end"] - cells["readable_start"] != len(ap)):
            raise ValueError("Inconsistent P67 v4 OTA identity policy")
        marker = b'"miwear_model": "' + profile["ota_model"].encode() + b'"'
        build_prefix = b"ro.build.id="
    if (len(ap) != profile["ap_size_bytes"]
            or hashlib.sha256(ap).hexdigest() != profile["ap_sha256"] or marker not in ap):
        raise ValueError("Wrong installer AP identity")
    for key, prefix in (("version", b"ro.build.version="), ("build", build_prefix)):
        offset = cells[key + "_address"] - cells["readable_start"]
        record = prefix + profile["firmware_" + key].encode() + b"\n"
        if offset < len(prefix) or not ap.startswith(record, offset - len(prefix)):
            raise ValueError(f"Wrong AP {key} record")
    return ap


def build_preview(root: Path, target: str, ota: Path, render, prepare_assets) -> Path:
    profile = tomllib.loads((root / "firmwares" / target / "profile.toml").read_text())
    device_id = profile["device_id"]
    if (profile["target_id"] != target or target != device_id + "-" + profile["firmware_version"]
            or profile.get("preview") != "installer"
            or (profile.get("native_ready", True) and "preview" not in profile["installer"])):
        raise ValueError("Invalid preview profile")
    device = tomllib.loads((root / "devices" / device_id / "device.toml").read_text())
    display = device["display"]
    size = (display["width"], display["height"])
    if device["device_id"] != device_id or size not in ((336, 480), (432, 514)):
        raise ValueError("Invalid installer preview display")
    verify_firmware(ota, profile)
    installer = profile["installer"]
    if "preview" in installer:
        if installer["preview"]["watchface_id"] == installer["watchface_id"]:
            raise ValueError("Preview would replace the production installer")
        profile["installer"] = {**installer, **installer["preview"]}
    work = root / "build" / target / "ui-preview"
    assets = prepare_assets(target, "lvgl9", device_id, dist=work, preview=True)
    version = tomllib.loads((root / "core/Cargo.toml").read_text())["package"]["version"]
    source = (root / "loader/watchface/preview.lua").read_text()
    loader = assets / "loader.lua"
    loader.write_text(render(source, version, device_id, profile["firmware_version"]), "utf-8")
    names = ["loader_main.bin", "loader_settings.bin", "loader_log.bin", "loader_reset.bin"]
    resources = [(name, (assets / name).read_bytes()) for name in names]
    output = root / "dist" / target / "chaos-ui.bin"
    report = build_installer_package(target, profile, loader, resources, output,
                                     encode_preview(assets / "loader_main.bin"))
    package = output.read_bytes()
    if decode_preview(package, struct.unpack_from("<I", package, 32)[0])[:2] != size:
        raise ValueError("Wrong installer preview geometry")
    report.update(target=target, display=display, core_version=version, native=False,
                  sha256=hashlib.sha256(package).hexdigest(), ap_sha256=profile["ap_sha256"],
                  ota_sha256=profile["ota_sha256"], mode="installer-preview")
    (output.parent / "ui-report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2)+"\n")
    return output
