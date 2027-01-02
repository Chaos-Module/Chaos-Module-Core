"""Check the actual installer payloads after build.py --all --release."""
import hashlib
import json
from pathlib import Path
import sys
from xml.etree import ElementTree

from verify_artifacts import ROOT, parse_container
from build import discover_targets, load_target_config
from toolchain.cube_package import inspect_package
from toolchain.release import installer_names


def verify(target):
    base = ROOT / "dist/release" / target
    manifest = json.loads((base / "manifest.json").read_text())
    device, firmware, _ = load_target_config(target)
    assert manifest["target"] == target and manifest["ap_sha256"] == firmware["ap_sha256"]
    compiled = ROOT / "build" / target / "release" / target / "cube-modules/build-report.json"
    expected = {m["id"]: Path(m["source_repository"]).name
                for m in json.loads(compiled.read_text())["modules"]}
    assert expected and "Chaos-Module-FeaturePack" not in expected.values()
    assert {m["id"]: m["repository"] for m in manifest["modules"]} == expected
    files = set()
    assets = {}
    for module in manifest["modules"]:
        name = module["repository"]
        path = base / "cube" / name / f"{name}.cube"
        files.add(path)
        package = inspect_package(path, firmware)
        assert package["id"] == module["id"] and package["package_sha256"] == module["sha256"]
        assets[f'_lua/_Lua/cube-{module["id"]}.bin'] = path.read_bytes()
    assert set((base / "cube").rglob("*.cube")) == files
    names = installer_names(target)
    expected_installers = {names["core"], names["full"]}
    assert {p.name for p in (base / "core").glob("*.bin")} == expected_installers
    assert set(manifest["installers"]) == expected_installers
    for variant in ("little", "full"):
        path = base / "core" / names["core" if variant == "little" else "full"]
        data = path.read_bytes()
        assert hashlib.sha256(data).hexdigest() == manifest["installers"][path.name]
        assert data[0x68:0xa8].split(b"\0", 1)[0] == f"Chaos {variant.title()} {target}".encode()
        report_path = ROOT / "build" / target / "release" / ("core" if variant == "little" else "full")
        report = json.loads((report_path / "build-report.json").read_text(encoding="utf-8"))
        project = report_path / "watchface"
        face = firmware["installer"]["watchface_id"]
        assert data[0x28:0x35] == face.encode("ascii") + b"\0"
        description = ElementTree.parse(project / "description.xml")
        layout = ElementTree.parse(project / "resources/manifest.xml").getroot()
        assert description.findtext("pkgName") == description.findtext("_id") == layout.get("id") == face
        assert description.findtext("deviceType") == device["device_id"].upper()
        assert description.findtext("name") == layout.get("name") == f"Chaos {variant.title()} {target}"
        attrs = json.loads((project / "editor.config.json").read_text())["themes"][0]["children"][0]["attrs"]
        for axis, key in (("w", "width"), ("h", "height")):
            assert attrs[axis] == int(layout.get(key)) == device["display"][key]
        assert report["edition"] == variant.title() and report["installer"]["sha256"] == manifest["installers"][path.name]
        assert report["cube_intake"]["startup_progress"] == bool(manifest["modules"])
        if target == "n67-3.1.190":
            assert report["autostart_registration"] == "unsupported"
            assert report["loader_boot_inject"] == "loader-watchface"
        assert {p["id"]: p["package_sha256"] for p in report["cube_intake"]["packages"]} == {
            m["id"]: m["sha256"] for m in manifest["modules"]}
        contents = parse_container(data)
        if target == "n67-3.1.190" and variant == "full":
            payload = {Path(r["name"]).name: r["payload"] for r in contents}
            assert "chaos_core.bin" not in payload
            for name in ("n67-stage1.bin", "chaos_core.n67b", "n67_backend.bin", "notice_icon.bin"):
                assert payload[name] == (project.parent / "assets" / name).read_bytes()
        assert not any(r["name"].endswith((".cube", ".ko")) for r in contents)
        records = [r for r in contents if Path(r["name"]).name.startswith("cube-")]
        assert len(records) == (len(files) if variant == "full" else 0)
        assert {r["name"]: r["payload"] for r in records} == (assets if variant == "full" else {})
        if legacy := firmware["installer"].get("legacy_project_id"):
            payload = {Path(r["name"]).name: r["payload"] for r in contents}
            assert legacy != face
            for identity in (face, legacy):
                directory = f"/data/app/watchface/market/{identity}/_lua/_Lua".encode("ascii")
                assert b'"' + directory + b'"' in payload["loader.lua"]
                for name in ["nav_back.bin", "chaos_icon.bin", *(Path(r["name"]).name for r in records)]:
                    assert directory + b"/" + name.encode("ascii") + b"\0" in payload["chaos_core.bin"], name
    print(f"{target}: both installers and {len(files)} standalone Cubes verified")


if __name__ == "__main__":
    for target in sys.argv[1:] or discover_targets():
        verify(target)
