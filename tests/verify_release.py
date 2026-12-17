"""Check the actual installer payloads after build.py --all --release."""
import hashlib
import json
from pathlib import Path
import sys

from verify_artifacts import ROOT, parse_container
from build import discover_targets, load_target_config
from toolchain.cube_package import inspect_package


def verify(target):
    base = ROOT / "dist/release" / target
    manifest = json.loads((base / "manifest.json").read_text())
    _, firmware, _ = load_target_config(target)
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
    assert {p.name for p in (base / "core").glob("*.bin")} == {"chaos-core.bin", "chaos-full.bin"}
    for variant in ("core", "full"):
        path = base / "core" / f"chaos-{variant}.bin"
        data = path.read_bytes()
        assert hashlib.sha256(data).hexdigest() == manifest["installers"][path.name]
        records = [r for r in parse_container(data) if Path(r["name"]).name.startswith("cube-")]
        assert len(records) == (len(files) if variant == "full" else 0)
        assert {r["name"]: r["payload"] for r in records} == (assets if variant == "full" else {})
    print(f"{target}: both installers and {len(files)} standalone Cubes verified")


if __name__ == "__main__":
    for target in sys.argv[1:] or discover_targets():
        verify(target)
