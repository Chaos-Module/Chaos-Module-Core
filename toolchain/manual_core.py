"""Build a manual-only Core against the verified RW6 module contract."""

import hashlib
import os
import shutil
import subprocess
import tomllib

from toolchain.elf_postprocess import validate_artifact
from toolchain.installer_preview import verify_firmware

TARGET = "p65-3.100.031"
ASSETS = ("about_logo.bin", "chaos_icon.bin")


def compile_core(build, target, ota):
    if target != TARGET:
        raise ValueError("No manual ET_REL adapter for this target")
    root = build.ROOT
    fw_dir = root / "firmwares" / target
    profile = tomllib.loads((fw_dir / "profile.toml").read_text())
    device = tomllib.loads((root / "devices/p65/device.toml").read_text())
    manual = profile["loader"]["manual"]
    if (
        profile["target_id"] != target
        or profile["device_id"] != device["device_id"]
        or target != device["device_id"] + "-" + profile["firmware_version"]
        or profile["loader"]["type"] != "nuttx-modlib-elf32-rel"
        or manual["entry"] != "chaos_core_init"
        or manual["elf_type"] != "ET_REL"
        or (device["display"]["width"], device["display"]["height"]) != (432, 514)
        or device["cpu"]["rust_target"] != "thumbv8m.main-none-eabi"
    ):
        raise ValueError("Wrong manual Core profile or device")
    verify_firmware(ota, profile)
    work = root / "build" / target / "manual"
    work.mkdir(parents=True, exist_ok=True)
    version = tomllib.loads((root / "core/Cargo.toml").read_text())["package"][
        "version"
    ]
    assets = build.prepare_target_assets(target, "lvgl9", "p65", dist=work)
    digest = hashlib.sha256(target.encode() + b"\0")
    for name in ASSETS:
        digest.update(name.encode() + b"\0" + (assets / name).read_bytes())
    asset_dir = "/data/chaos/assets/" + digest.hexdigest()
    build.generate_identity(device, profile, work / "identity.rs")
    flags, mode = manual["status_open_flags"], manual["status_mode"]
    ids = manual["app_ids"]
    if (
        (flags, mode) != (0x26, 0o666)
        or len(set(ids)) != len(ids)
        or not ids
        or not all(0 < i < 65536 for i in ids)
    ):
        raise ValueError("Invalid manual registration ABI")
    lines = [
        f"pub const APP_ID_CANDIDATES: [u16; {len(ids)}] = {ids};",
        f"pub const STATUS_OPEN_FLAGS: i32 = {flags};",
        f"pub const STATUS_MODE: i32 = {mode};",
    ]
    for path in sorted((fw_dir / "symbols").glob("*.toml")):
        table = tomllib.loads(path.read_text())
        if table["target_id"] != target or table["schema"] != 1:
            raise ValueError("Wrong symbol table identity")
        for row in table["symbol"]:
            if (
                row["status"] not in ("static_recovered", "device_proven")
                or row["isa"] != "thumb"
                or row["calling_convention"] != "arm-aapcs"
                or not row["address"] & 1
                or not row["evidence"]
            ):
                raise ValueError("Unverified binding " + row["name"])
            lines.append(
                f"pub const {row['name'].upper()}: usize = {row['address']:#x};"
            )
    (work / "manual.rs").write_text("\n".join(lines) + "\n")
    arch = device["cpu"]["rust_target"]
    env = dict(
        os.environ,
        CHAOS_BINDINGS_DIR=str(work),
        CHAOS_VERSION=version,
        CHAOS_ASSET_DIR=asset_dir,
        CARGO_TARGET_DIR=str(work / "cargo"),
    )
    subprocess.run(
        [
            "cargo",
            "build",
            "--locked",
            "-p",
            "chaos-ui",
            "--release",
            "--target",
            arch,
            "--features",
            "display-432x514",
        ],
        cwd=root,
        env=env,
        check=True,
    )
    ui = work / "cargo" / arch / "release/libchaos_ui.rlib"
    obj, elf = work / "core.a", work / "chaos_core.elf"
    subprocess.run(
        [
            "rustc",
            "--edition=2021",
            "--crate-type=staticlib",
            "--target",
            arch,
            "--cfg",
            "chaos_manual_entry",
            "--extern",
            f"chaos_ui={ui}",
            "-Cpanic=abort",
            "-Copt-level=z",
            "-Clto=fat",
            "-Ccodegen-units=1",
            "-Crelocation-model=static",
            "-Cforce-unwind-tables=no",
            "--emit=link",
            "core/src/manual_entry.rs",
            "-o",
            str(obj),
        ],
        cwd=root,
        env=env,
        check=True,
    )
    subprocess.run(
        [
            shutil.which("ld.lld") or "/opt/homebrew/bin/ld.lld",
            "-r",
            "--gc-sections",
            "-u",
            manual["entry"],
            "-e",
            manual["entry"],
            "-T",
            build.LINKER_SCRIPT,
            obj,
            "-o",
            elf,
        ],
        check=True,
    )
    info = validate_artifact(elf, entry_symbol=manual["entry"])
    return work, profile, version, asset_dir, info
