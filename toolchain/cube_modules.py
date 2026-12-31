"""Build pinned official Cube submodules without external SDK/tool repositories."""
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import tomllib

from toolchain.cube_authoring import native_archive, package
from toolchain.cube_package import PACKAGE_ID, inspect_package, prepare_device_package
from toolchain.imagegen import decode_for_verify


def git(repository: Path, *args: str) -> str:
    return subprocess.check_output(["git", "-C", str(repository), *args], text=True).strip()


def pinned(repository: Path, revision: str) -> None:
    if Path(git(repository, "rev-parse", "--show-toplevel")).resolve() != repository.resolve():
        raise ValueError(f"Initialize submodule {repository.name} with git submodule update --init --recursive")
    if git(repository, "rev-parse", "HEAD") != revision or git(repository, "status", "--porcelain"):
        raise ValueError(f"Cube catalog requires clean, pinned submodule {repository.name}")


def source_file(repository: Path, name: str) -> Path:
    if not isinstance(name, str) or Path(name).is_absolute() or ".." in Path(name).parts:
        raise ValueError("Cube source paths must be strings")
    path = (repository / name).resolve(strict=True)
    if not path.is_relative_to(repository.resolve()) or not path.is_file():
        raise ValueError(f"Cube source escapes its module repository: {name}")
    return path


# The first-party FPS Cube ships in this tree until it has its own remote.
# Pin all inputs explicitly; never grant a service role by package name alone.
FPS_REPO = "modules/Chaos-Module-FpsMeter"
FPS_REVISION = "e0c430861a5a273cbd08d31dd0ca78aa91c247b7c50456b2d8676fe73e7c444d"

def verify_fps(repository: Path) -> None:
    digest = hashlib.sha256()
    for name in ("cube/build.toml", "cube/main.c", "cube/manifest.json", "module.toml"):
        raw = source_file(repository, name).read_bytes().replace(b"\r\n", b"\n")
        digest.update(name.encode() + b"\0" + raw + b"\0")
    if digest.hexdigest() != FPS_REVISION:
        raise ValueError("Unexpected in-tree FPS Cube source revision")


def discover(root: Path, target: str) -> tuple[list[dict], list[dict]]:
    selected, skipped, identifiers = [], [], set()
    entries = git(root, "ls-files", "--stage", "--", "modules/").splitlines()
    if target == "p67-3.101.043" and (root / FPS_REPO).is_dir():
        entries.append(f"in-tree {FPS_REVISION} 0\t{FPS_REPO}")
    for entry in entries:
        fields, relative = entry.split("\t", 1)
        mode, revision, stage = fields.split()
        repository = root / relative
        if mode == "in-tree" and relative == FPS_REPO:
            verify_fps(repository)
        elif mode == "160000" and stage == "0":
            pinned(repository, revision)
        else:
            continue
        manifest = repository / "cube/manifest.json"
        if not manifest.is_file():
            skipped.append({"repository": relative, "reason": "shared dependency compiled with Core; no standalone Cube package"})
            continue
        recipe = tomllib.loads((repository / "cube/build.toml").read_text(encoding="utf-8"))
        if set(recipe) - {"schema", "source", "rust_model", "targets", "icon", "licenses", "resources", "blocked", "n67"}:
            raise ValueError(f"Unsupported fields in Cube build recipe: {relative}")
        if (repository / "cube/resources").exists():
            raise ValueError(f"Cube resources need an explicit packaging recipe: {relative}")
        resources = recipe.get("resources", [])
        if (not isinstance(resources, list) or any(not isinstance(name, str) or not name.startswith("assets/")
                or Path(name).as_posix() != name or "\\" in name for name in resources)
                or len(set(resources)) != len(resources)):
            raise ValueError(f"Invalid Cube resources: {relative}")
        for name in resources:
            source_file(repository, name)
        licenses=recipe.get("licenses",[])
        if (not isinstance(licenses,list) or any(not isinstance(name,str) for name in licenses)
                or len(set(licenses))!=len(licenses)):
            raise ValueError(f"Invalid Cube license files: {relative}")
        for name in licenses:source_file(repository,name)
        targets = recipe.get("targets", [])
        if (recipe.get("schema") != 1 or not isinstance(targets, list)
                or any(not isinstance(item, str) or not item.strip() for item in targets) or len(set(targets)) != len(targets)):
            raise ValueError(f"Invalid Cube build recipe: {relative}/cube/build.toml")
        metadata = json.loads(manifest.read_text(encoding="utf-8"))
        if not isinstance(metadata, dict):
            raise ValueError(f"Cube package manifest must be an object: {relative}")
        identifier = metadata.get("id")
        if not isinstance(identifier, str) or not PACKAGE_ID.fullmatch(identifier) or identifier in identifiers:
            raise ValueError(f"Invalid or duplicate Cube module ID: {identifier!r}")
        identifiers.add(identifier)
        # A recipe can narrow a module's supported targets, never widen them.
        # Only exact target IDs are matched. No device-name or wildcard fallback.
        declaration = repository / "module.toml"
        module = tomllib.loads(source_file(repository, "module.toml").read_text(encoding="utf-8")) if declaration.is_file() else {}
        if module and module.get("id") != identifier:
            raise ValueError(f"Cube ID mismatch in {relative}/module.toml")
        declared = module.get("targets", [])
        if (not isinstance(declared, list)
                or any(not isinstance(item, str) or not item.strip() for item in declared)
                or len(set(declared)) != len(declared)):
            raise ValueError(f"Invalid targets in {relative}/module.toml")
        reason = recipe.get("blocked")
        if "blocked" in recipe and (not isinstance(reason, str) or not reason.strip()):
            raise ValueError(f"Missing Cube development blocker: {relative}")
        supported = [] if reason else sorted(set(targets) & set(declared))
        if target not in supported:
            if target not in targets:
                reason = f"unsupported target {target} in cube/build.toml"
            elif not reason:
                reason = f"unsupported target {target} in module.toml"
            skipped.append({"repository": relative, "id": identifier, "reason": reason,
                            "supported_targets": supported})
            continue
        # LVGL8 modules have separate, explicitly labelled local features.
        # Select only after both exact-target declarations pass.
        if target == "n67-3.1.190" and "n67" in recipe:
            variant = recipe["n67"]
            if (not isinstance(variant, dict) or set(variant) != {"source", "name"}
                    or not isinstance(variant["name"], str) or not variant["name"].strip()
                    or module.get("n67", {}).get("host_min_size") != 276):
                raise ValueError(f"Invalid N67 Cube variant: {relative}")
            recipe = {"source": variant["source"], "icon": recipe["icon"]}
            metadata = dict(metadata, name=variant["name"])
            resources = []
        source = source_file(repository, recipe["source"])
        model = source_file(repository, recipe["rust_model"]) if "rust_model" in recipe else None
        if model and (model.suffix != ".rs" or source.suffix != ".c"):
            raise ValueError(f"Invalid Cube Rust model in {relative}")
        if source.suffix not in (".rs", ".c"):
            raise ValueError(f"Unsupported Cube source language: {source.name}")
        icon = recipe.get("icon")
        if not isinstance(icon, dict) or len(icon) != 1 or next(iter(icon)) not in ("file", "script", "shared"):
            raise ValueError(f"Invalid icon in Cube build recipe: {relative}")
        kind, value = next(iter(icon.items()))
        if kind == "shared":
            if value != "chaos":
                raise ValueError(f"Unknown shared Cube icon: {value!r}")
        else:
            source_file(repository, value)
        selected.append({"repository": repository, "relative": relative, "revision": revision, "rust_model": model,
                         "metadata": metadata, "supported_targets": supported, "source": source, "icon": icon,"licenses":licenses, "resources": resources})
    return sorted(selected, key=lambda item: item["metadata"]["id"]), skipped


def shared_icon(root: Path) -> bytes:
    # Convert the existing, licensed Chaos icon; do not borrow a Cube asset.
    rgba, width, height = decode_for_verify((root / "loader/watchface/assets/chaos_icon.bin").read_bytes())
    icon = bytearray(struct.pack("<IHHI", 0x1019, 90, 90, 360))
    for y in range(90):
        for x in range(90):
            start = ((y * height // 90) * width + x * width // 90) * 4
            pixel = rgba[start:start + 4]
            icon.extend(pixel if (2*x-89)**2 + (2*y-89)**2 <= 90**2 else bytes(4))
    return bytes(icon)


def build_all(root: Path, build: Path, dist: Path, firmware: dict, symbols: list[dict], *,
              only: set[str] | None = None, approved_hashes: dict[str, str] | None = None) -> list[Path]:
    target = firmware["target_id"]
    modules, skipped = discover(root, target)
    for item in skipped:
        print(f'[cube] Skip {item["repository"]}: {item["reason"]}')
    if only is not None:
        missing = only - {module["metadata"]["id"] for module in modules}
        if missing:
            raise ValueError(f"Required Core Cube modules unavailable for {target}: {sorted(missing)}")
        modules = [module for module in modules if module["metadata"]["id"] in only]
    outputs, reports = [], []
    for module in modules:
        repository, metadata = module["repository"], module["metadata"]
        identifier = metadata["id"]
        work_root = build / target / "cube-modules"
        work_root.mkdir(parents=True, exist_ok=True)
        output = dist / target / "cube-modules" / identifier / (identifier + ".cube")
        output.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix=identifier+"-", dir=work_root) as name:
            work = Path(name)
            kind, value = next(iter(module["icon"].items()))
            if kind == "script":
                icon_path = work / "icon.bin"
                subprocess.run([sys.executable, str(source_file(repository, value)), str(icon_path)], check=True)
                icon = icon_path.read_bytes()
            else:
                icon = shared_icon(root) if kind == "shared" else source_file(repository, value).read_bytes()
            native = native_archive(module["source"], work, firmware, symbols, module.get("rust_model"))
            staged = work / (identifier + ".cube")
            resources={"resources/licenses/"+name:source_file(repository,name).read_bytes() for name in module["licenses"]}
            for name in module.get("resources", []):
                resources["resources/" + name] = source_file(repository, name).read_bytes()
            if resources:package(staged, metadata, firmware, native, icon,resources=resources)
            else:package(staged, metadata, firmware, native, icon)
            report = inspect_package(staged, firmware)
            if module["relative"] == FPS_REPO:
                verify_fps(repository)
            else:
                pinned(repository, module["revision"])
            if target == "n67-3.1.190":
                # N67 delivery adds a derived image. Pin the actual distributed
                # bytes, after checking the original against the build digest.
                # Intake must still reject any modified or caller-supplied file.
                report, archive = prepare_device_package(
                    staged, firmware, expected_sha256=report["package_sha256"])
                output.write_bytes(archive)
            else:
                output.write_bytes(staged.read_bytes())
            if approved_hashes is not None:
                approved_hashes[identifier] = report["package_sha256"]
        report.update(supported_targets=module["supported_targets"], source_commit=module["revision"], source_gitlink=module["revision"], source_dirty=False,
                      source_repository=module["relative"], artifact=output.relative_to(dist / target).as_posix())
        if module["relative"] == FPS_REPO:
            report.update(source_commit=None, source_gitlink=None, source_sha256=FPS_REVISION)
        (output.parent / "build-report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")
        outputs.append(output)
        reports.append(report)
        print(f'[cube] Built {identifier} {metadata["version"]} for {target}: {output}')
    summary = dist / target / "cube-modules/build-report.json"
    summary.parent.mkdir(parents=True, exist_ok=True)
    summary.write_text(json.dumps({"target_id": target, "modules": reports, "skipped": skipped}, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")
    print(f"[cube] {target}: built {len(outputs)} package(s), skipped {len(skipped)} submodule(s)")
    return outputs
