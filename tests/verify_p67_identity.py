"""Run the packaged read-only watchface against the exact P67 v4 build.prop."""
import argparse
import hashlib
import json
import struct
import subprocess
import tempfile
import tomllib
from pathlib import Path

from verify_artifacts import ROOT, failures, parse_container
import build
from toolchain.imagegen import decode_for_verify
from toolchain.installer_preview import verify_firmware
from toolchain.preview import decode_preview

TARGET = "p67-4.103.053"


def verify(ota, lua):
    profile = tomllib.loads((ROOT / "firmwares" / TARGET / "profile.toml").read_text())
    ap = verify_firmware(ota, profile)
    cells = profile["boot_identity"]
    start = cells["version_address"] - cells["readable_start"] - len(b"ro.build.version=")
    assert ap[start - 16:start] == b"build.prop".ljust(16, b"\0")
    properties = ap[start:ap.index(b"\0", start)]
    assert len(properties) <= 4096 and properties.endswith(b"\n")
    directory = ROOT / "dist" / TARGET
    blob = (directory / "chaos-ui.bin").read_bytes()
    report = json.loads((directory / "ui-report.json").read_text())
    assert report["native"] is False and report["target"] == TARGET
    assert report["sha256"] == hashlib.sha256(blob).hexdigest() and report["total_bytes"] == len(blob)
    for field in ("ap_sha256", "ota_sha256"):
        assert report[field] == profile[field]
    installer = profile["installer"]
    assert blob[40:52].decode("ascii") == installer["preview"]["watchface_id"] != installer["watchface_id"]
    assert struct.unpack_from("<I", blob, 4)[0] == installer["preview"]["container_version"]
    assert decode_preview(blob, struct.unpack_from("<I", blob, 32)[0])[:2] == (336, 480)
    records = parse_container(blob)
    assert not failures, failures
    names = ["loader.lua", "loader_main.bin", "loader_settings.bin", "loader_log.bin", "loader_reset.bin"]
    assert report["resources"] == [r["name"] for r in records] == ["_lua/_Lua/" + n for n in names]
    for item, height in zip(records[1:], [480, 433, 480, 480], strict=True):
        assert decode_for_verify(item["payload"])[1:] == (336, height)
    source = records[0]["payload"]
    assert not any(word in source for word in (b"@CHAOS_", b"os.execute", b".ko", b"insmod", b"io.write"))
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        (root / "loader.lua").write_bytes(source)
        (root / "build.prop").write_bytes(properties)
        subprocess.run([lua, "tests/run_p67_identity.lua", root], cwd=ROOT, check=True)
        # Exercise the normal template with no deployment functions. No
        # native artifact is required or emitted by this negative test.
        loader = (ROOT / "loader/watchface/loader.lua").read_text()
        metadata = {name: {"size": 1, "adler32": 1} for name in [*build.CORE_RESOURCES, "chaos_core.bin"]}
        rendered = build.render_loader(loader, report["core_version"], "/data/chaos/assets/" + "a" * 64,
                                       metadata, device_id=profile["device_id"],
                                       firmware_version=profile["firmware_version"])
        (root / "loader.lua").write_text(rendered)
        subprocess.run([lua, "tests/run_p67_identity.lua", root, "installer"], cwd=ROOT, check=True)
        # A pre-OTA installer might remain selected after the device upgrades.
        legacy = build.render_loader(loader, report["core_version"], "/data/chaos/assets/" + "b" * 64,
                                     metadata, device_id="p67", firmware_version="3.101.043")
        (root / "loader.lua").write_text(legacy)
        subprocess.run([lua, "tests/run_p67_identity.lua", root, "legacy"], cwd=ROOT, check=True)
    print(f"{TARGET} package, preview and four LVGL images verified: {report['sha256']}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ota", type=Path)
    parser.add_argument("--lua", default="lua")
    args = parser.parse_args()
    verify(args.ota, args.lua)
