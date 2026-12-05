"""Independent ARM ELF builds for P2 SDK and lifecycle validation."""

import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import tomllib

from toolchain.elf_postprocess import DESCRIPTOR_ABI, validate_artifact

MODULE_ID = re.compile(r"[a-z][a-z0-9_]{0,30}\Z")
ENTRY = "CHAOS_MODULE_DESCRIPTOR"


def _git(repository: Path, *args: str) -> str:
    return subprocess.check_output(["git", "-C", str(repository), *args], text=True).strip()


def _module_manifests(root: Path):
    entries = _git(root, "ls-files", "--stage", "--", "modules/")
    for entry in entries.splitlines():
        fields, relative = entry.split("\t", 1)
        mode, revision, stage = fields.split()
        if mode != "160000" or stage != "0":
            continue
        manifest = root / relative / "module.toml"
        if manifest.is_file():
            yield manifest.parent, revision, tomllib.loads(manifest.read_text(encoding="utf-8"))


def official_module_ids(root: Path, target: str) -> list[str]:
    return sorted(manifest["id"] for _, _, manifest in _module_manifests(root)
                  if manifest.get("entry") == ENTRY and manifest.get("sdk_abi") == DESCRIPTOR_ABI
                  and target in manifest.get("targets", []))


def _selected_module(root: Path, module_id: str) -> tuple[Path, str, dict]:
    if not MODULE_ID.fullmatch(module_id):
        raise ValueError(f"Invalid module ID {module_id!r}")
    modules = [entry for entry in _module_manifests(root) if entry[2].get("id") == module_id]
    if len(modules) != 1:
        raise ValueError(f"Expected one initialized submodule for {module_id!r}, found {len(modules)}")
    return modules[0]


def build_module(root: Path, build: Path, dist: Path, firmware: dict, rust_target: str, module_id: str) -> dict:
    repository, gitlink, manifest = _selected_module(root, module_id)
    return build_repository(root, build, dist, firmware, rust_target, repository, manifest, gitlink)


def build_repository(root: Path, build: Path, dist: Path, firmware: dict, rust_target: str,
                     repository: Path, manifest: dict, gitlink: str | None = None) -> dict:
    """Build a standalone Git repository without registering a Core submodule."""
    repository = repository.resolve()
    module_id = manifest["id"]
    if not isinstance(module_id,str) or not MODULE_ID.fullmatch(module_id):
        raise ValueError("Invalid module ID")
    target = firmware["target_id"]
    if (target not in manifest.get("targets", []) or manifest.get("sdk_abi") != DESCRIPTOR_ABI
            or manifest.get("entry") != ENTRY):
        raise ValueError(f"Module {module_id!r} has no P2 ABI support for {target}")
    cargo_manifest = repository / "Cargo.toml"
    package = tomllib.loads(cargo_manifest.read_text(encoding="utf-8"))["package"]
    if package["version"] != manifest["version"]:
        raise ValueError(f"Cargo and module versions disagree for {module_id!r}")

    cache = build / target / "modules" / module_id
    sdk = root / "sdk"
    sdk_patch = f"patch.crates-io.chaos-sdk.path={json.dumps(sdk.as_posix())}"
    ui_patch = f"patch.crates-io.chaos-ui.path={json.dumps((root/'modules/Chaos-UI-Components').as_posix())}"
    patches=["--config",sdk_patch]
    lock=tomllib.loads((repository/"Cargo.lock").read_text(encoding="utf-8"))
    if any(item['name']=='chaos-ui' for item in lock.get('package',[])):
        patches += ["--config",ui_patch]
    subprocess.run([
        "cargo", *patches, "build", "--offline", "--locked", "--release",
        "--target", rust_target, "--target-dir", str(cache), "--manifest-path", str(cargo_manifest),
    ], cwd=root, check=True)
    archive = cache / rust_target / "release" / f"lib{package['name'].replace('-', '_')}.a"
    unverified = cache / "module.elf"
    lld = shutil.which("ld.lld")
    if lld is None:
        raise ValueError("ld.lld is required to link independent modules")
    subprocess.run([
        lld, "-r", "--gc-sections", "--strip-debug", "-u", ENTRY,
        "-T", str(root / "toolchain/module.ld"), "-o", str(unverified), str(archive),
    ], cwd=root, check=True)
    verification = validate_artifact(unverified, descriptor_id=module_id)
    output = dist / target / "modules" / module_id
    output.mkdir(parents=True, exist_ok=True)
    artifact = output / f"{module_id}.elf"
    shutil.copy2(unverified, artifact)
    if firmware["loader"]["type"] == "n67-staged-owned-buffer":
        from toolchain.n67_loader import EntryKind, build_bundle, validate_module_bundle
        body, _ = build_bundle(artifact.read_bytes(), ENTRY, entry_kind=EntryKind.LEGACY_MODULE)
        artifact = output / f"{module_id}.n67b"
        artifact.write_bytes(body)
        verification = validate_module_bundle(body, module_id)
    # Ready-to-copy device tree; N67 uses its verified backend transport under
    # the common device filename, while the audit ELF remains above.
    deployed = dist / target / "plugin" / module_id / "module.elf"
    deployed.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(artifact, deployed)
    report = {
        "manifest": manifest,
        "target": target,
        "ap_sha256": firmware["ap_sha256"],
        "source_commit": _git(repository, "rev-parse", "HEAD"),
        "source_gitlink": gitlink,
        "source_dirty": bool(_git(repository, "status", "--porcelain")),
        "sdk_commit": _git(root, "log", "-1", "--format=%H", "--", "sdk"),
        "ui_commit": _git(root / "modules/Chaos-UI-Components", "rev-parse", "HEAD"),
        "rustc": subprocess.check_output(["rustc", "--version"], cwd=root, text=True).strip(),
        "sha256": hashlib.sha256(artifact.read_bytes()).hexdigest(),
        "artifact": artifact.name,
        "deployment_artifact": str(deployed.relative_to(dist / target)),
        "device_path": f"/data/chaos/plugin/{module_id}/module.elf",
        "verification": verification,
        "device_load_verified": False,
    }
    (output / "build-report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"[module] {artifact} ({verification['size_bytes']} bytes)")
    return report


def build_external(root: Path, repository: Path, firmware: dict, rust_target: str) -> dict:
    from toolchain.module_package import create_package
    repository = repository.resolve(strict=True)
    if Path(_git(repository, "rev-parse", "--show-toplevel")).resolve() != repository:
        raise ValueError("--module-path must be the root of an independent Git repository")
    manifest = tomllib.loads((repository / "module.toml").read_text(encoding="utf-8"))
    report = build_repository(root,repository/'build',repository/'dist',firmware,rust_target,repository,manifest)
    output = repository / 'dist' / firmware['target_id'] / 'modules' / manifest['id']
    source = output / 'package-source.json'
    source.write_text(json.dumps({**manifest,'target':firmware['target_id']})+'\n',encoding='utf-8')
    package = output / (manifest['id'] + '.chaos-module')
    create_package(output / report['artifact'],source,package,firmware)
    shutil.copy2(package,repository/'dist'/firmware['target_id']/'plugin'/manifest['id']/'module.chaos-module')
    print(f"[package] {package}")
    return report
