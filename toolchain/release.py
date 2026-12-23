"""Publish matched Core installers and individually deliverable official Cubes."""
import json
from pathlib import Path
import shutil
import sys
import tempfile

from .cube_modules import build_all
from .cube_package import prepare_device_package


INSTALLER_DEVICE_SUFFIX = {
    "p67": "10pro",
    "n67": "9pro",
    "p65": "rw6",
}


def installer_names(target: str) -> dict[str, str]:
    """Return the release installer names for a target's device family."""
    device_id = target.split("-", 1)[0]
    suffix = INSTALLER_DEVICE_SUFFIX.get(device_id, device_id)
    return {
        "core": f"chaos-little-{suffix}.bin",
        "full": f"chaos-full-{suffix}.bin",
    }


def publish(stage: Path, destination: Path) -> None:
    previous = stage.parent / "previous"
    if destination.exists():
        destination.rename(previous)
    try:
        stage.rename(destination)
    except BaseException:
        if previous.exists():
            previous.rename(destination)
        raise


def build_release(host, target: str) -> Path:
    try:
        from elftools.elf.elffile import ELFFile  # noqa: F401
    except ImportError as error:
        raise RuntimeError(
            "Release builds require pyelftools. Install the pinned host dependency "
            f"for this interpreter with `{sys.executable} -m pip install -r requirements-build.txt`."
        ) from error

    _, firmware, symbols = host.load_target_config(target)
    work = host.BUILD_DIR / target / "release"
    hashes = {}
    paths = build_all(host.ROOT, host.BUILD_DIR, work, firmware, symbols,
                      approved_hashes=hashes)
    report = json.loads((work / target / "cube-modules/build-report.json").read_text())
    modules = {m["id"]: m for m in report["modules"]}
    if not paths or modules.keys() != hashes.keys() or len(paths) != len(modules):
        raise ValueError("Incomplete official Cube build")
    # Some targets add a load image to the archive before device delivery.
    approved = {}
    for path in paths:
        identifier = path.stem
        metadata, _ = prepare_device_package(path, firmware, expected_sha256=hashes[identifier])
        if metadata["id"] != identifier:
            raise ValueError(f"Modified official Cube: {identifier}")
        approved[identifier] = metadata["package_sha256"]

    root = host.DIST_DIR / "release"
    root.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=root, prefix=f".{target}-") as temp:
        stage = Path(temp) / "new"
        (stage / "core").mkdir(parents=True)
        (stage / "cube").mkdir()
        manifest = {"target": target, "ap_sha256": firmware["ap_sha256"],
                    "installers": {}, "modules": [], "skipped": report["skipped"]}
        names = installer_names(target)
        for variant in ("core", "full"):
            output = work / variant
            host.build_target(target, False, approved_cubes=paths, bundle_cubes=True,
                              official_hashes=approved, output_dir=output, catalog_only=variant == "core")
            result = json.loads((output / "build-report.json").read_text())
            packages = result["cube_intake"]["packages"]
            if {p["id"]: p["package_sha256"] for p in packages} != approved:
                raise ValueError(f"{variant} approval mismatch")
            installer = stage / "core" / names[variant]
            shutil.copyfile(output / "chaos-installer.bin", installer)
            digest = host.sha256_file(installer)
            if digest != result["installer"]["sha256"]:
                raise ValueError(f"{variant} installer mismatch")
            manifest["installers"][installer.name] = digest
            for package in packages:
                identifier = package["id"]
                if bool(package["bundled_asset"]) != (variant == "full"):
                    raise ValueError(f"Incorrect {variant} payload: {identifier}")
                if variant == "core":
                    continue
                module = modules[identifier]
                name = Path(module["source_repository"]).name
                if not name.startswith("Chaos-Module-"):
                    raise ValueError(f"Unexpected module repository: {name}")
                dest = stage / "cube" / name / f"{name}.cube"
                dest.parent.mkdir()
                shutil.copyfile(output / package["artifact"], dest)
                if host.sha256_file(dest) != approved[identifier]:
                    raise ValueError(f"Cube digest mismatch: {identifier}")
                manifest["modules"].append({
                    "id": identifier, "repository": name, "commit": module["source_commit"],
                    "sha256": approved[identifier],
                })
        (stage / "manifest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n")
        publish(stage, root / target)
    return root / target
