"""Check the actual manual container and run the extracted Lua and KO."""

import argparse
import hashlib
import json
import struct
import subprocess
import tempfile
import tomllib
from pathlib import Path

from verify_artifacts import ROOT, failures, parse_container
from run_p65_stock_module_checks import TARGET, verify
from toolchain.imagegen import decode_for_verify
from toolchain.preview import decode_preview


def check(directory, ap, lua):
    profile = tomllib.loads((ROOT / "firmwares" / TARGET / "profile.toml").read_text())
    assert hashlib.sha256(ap).hexdigest() == profile["ap_sha256"]
    blob = (directory / "chaos-installer.bin").read_bytes()
    report = json.loads((directory / "build-report.json").read_text())
    assert report["target_id"] == TARGET and report["mode"] == "manual-registration"
    assert report["native"] and not report["autostart"] and not report["cube"]
    assert report["sha256"] == hashlib.sha256(blob).hexdigest()
    assert (
        struct.unpack_from("<I", blob, 4)[0]
        == profile["loader"]["manual"]["container_version"]
    )
    assert blob[0x28:0x34] == profile["installer"]["watchface_id"].encode()
    theme, offset = struct.unpack_from("<II", blob, 28)
    assert theme == 0x00400001 and decode_preview(blob, offset)[:2] == (432, 514)
    records = parse_container(blob)
    assert not failures, failures
    names = [
        "loader.lua",
        "loader_main.bin",
        "loader_incompatible.bin",
        "loader_log.bin",
        "about_logo.bin",
        "chaos_icon.bin",
        "nav_back.bin",
        "keyboard_more.bin",
        "scrolling_header.bin",
        "chaos_core.bin",
    ]
    assert (
        [r["name"] for r in records]
        == report["resources"]
        == ["_lua/_Lua/" + n for n in names]
    )
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        for name, record in zip(names, records):
            body = record["payload"]
            (root / name).write_bytes(body)
            if name.startswith("loader_"):
                assert decode_for_verify(body)[1:] == (432, 514)
        script = (root / "loader.lua").read_text()
        assert "@CHAOS_" not in script and "insmod " in script and "rc.d" not in script
        ko = root / "chaos_core.bin"
        assert ko.read_bytes() == (directory / "chaos_core.ko").read_bytes()
        assert hashlib.sha256(ko.read_bytes()).hexdigest() == report["ko"]["sha256"]
        verify(ap, ko)
        (root / "build.prop").write_bytes(ap[0x2FEE6C : 0x2FEE6C + 159])
        subprocess.run([lua, "tests/run_p65_manual.lua", root], cwd=ROOT, check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    parser.add_argument("--lua", default="lua")
    args = parser.parse_args()
    check(ROOT / "dist" / TARGET / "manual", args.ap.read_bytes(), args.lua)
