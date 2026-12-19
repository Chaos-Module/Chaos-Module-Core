#!/usr/bin/env python3
"""Verify the shipped RW6 preview and run its embedded Lua in the LVGL mock."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import tempfile
import tomllib

from verify_artifacts import ROOT, failures, parse_container
from toolchain.imagegen import decode_for_verify
from toolchain.preview import decode_preview

TARGET = "p65-3.100.031"


def verify(lua):
    directory = ROOT / "dist" / TARGET
    blob = (directory / "chaos-ui.bin").read_bytes()
    report = json.loads((directory / "ui-report.json").read_text())
    profile = tomllib.loads((ROOT / "firmwares" / TARGET / "profile.toml").read_text())
    installer = {**profile["installer"], **profile["installer"]["preview"]}
    assert installer["watchface_id"] != profile["installer"]["watchface_id"]
    assert report["native"] is False and report["mode"] == "installer-preview"
    assert report["target"] == profile["target_id"] == TARGET
    for key in ("ap_sha256", "ota_sha256"):
        assert report[key] == profile[key]
    assert report["total_bytes"] == len(blob)
    assert report["sha256"] == hashlib.sha256(blob).hexdigest()
    assert blob[0x28:0x34] == installer["watchface_id"].encode("ascii")
    assert struct.unpack_from("<I", blob, 4)[0] == installer["container_version"]
    assert struct.unpack_from("<I", blob, 16)[0] == installer["container_flags"]
    theme, offset = struct.unpack_from("<II", blob, 28)
    assert theme == installer["theme_word"] == 0x00400001
    assert decode_preview(blob, offset)[:2] == (432, 514)
    records = parse_container(blob)
    assert not failures, failures
    names = ["loader.lua"] + [f"loader_{page}.bin" for page in ("main", "settings", "log", "reset")]
    assert [r["name"] for r in records] == report["resources"] == ["_lua/_Lua/" + n for n in names]
    for record in records[1:]:
        assert decode_for_verify(record["payload"])[1:] == (432, 514)
    assert blob[offset+20:offset+report["preview_bytes"]] == records[1]["payload"][24:]
    source = records[0]["payload"].decode("utf-8")
    # The shared diagnostics use "io.open=" as a label. There must be
    # no file calls or deployment helpers in the RAM-only preview.
    source = source.replace('append_log("io.open=" .. api.open)', '')
    for token in ("io.open", "read_all(", "os.execute", "os.remove", "function install_core", "@CHAOS_", ".ko"):
        assert token not in source, token
    with tempfile.TemporaryDirectory() as tmp:
        entry = Path(tmp) / "loader.lua"
        entry.write_bytes(records[0]["payload"])
        subprocess.run([lua, "tests/run_p65_preview.lua", entry], cwd=ROOT, check=True)
    print(f"{TARGET}: verified container, embedded script and four images, SHA-256 {report['sha256']}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lua", default="lua")
    verify(parser.parse_args().lua)
