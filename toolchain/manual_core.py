"""Build a manual-only Core against the verified RW6 module contract."""

import hashlib
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import shutil
import subprocess
import tomllib

from toolchain.elf_postprocess import validate_artifact
from toolchain.installer_preview import verify_firmware

TARGET = "p65-3.100.031"
ASSETS = ("about_logo.bin", "chaos_icon.bin", "nav_back.bin", "keyboard_more.bin", "scrolling_header.bin")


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
    ap = verify_firmware(ota, profile)
    work = root / "build" / target / "manual"
    work.mkdir(parents=True, exist_ok=True)
    version = tomllib.loads((root / "core/Cargo.toml").read_text())["package"][
        "version"
    ]
    provider = root / "modules/Chaos-Module-ResourceMonitor"
    manifest = tomllib.loads((provider / "module.toml").read_text())
    if target not in manifest["manual_home"]["targets"]:
        raise ValueError("Home provider does not support " + target)
    metadata = json.loads((provider / "cube/manifest.json").read_text())
    if manifest["id"] != metadata["id"] or manifest["entry"]["sdk_abi"] != 1:
        raise ValueError("Home provider identity or ABI mismatch")
    zone = timezone(timedelta(hours=8))
    stamp = os.environ.get("SOURCE_DATE_EPOCH")
    built = datetime.fromtimestamp(int(stamp), zone) if stamp else datetime.now(zone)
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
            # The manual adapter exports function addresses only.
            if row["isa"] == "data":
                continue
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
        CHAOS_BUILD_TIME=built.strftime("%Y-%m-%d %H:%M"),
        CHAOS_PROVIDER_NAME=metadata["name"],
        CHAOS_PROVIDER_VERSION=metadata["version"],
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
    subprocess.run(
        ["cargo", "build", "--locked", "--release", "--target", arch,
         "-p", "chaos-module-resource-monitor", "-p", "chaos-sdk",
         "--features", "chaos-module-resource-monitor/manual-home"],
        cwd=root, env=env, check=True,
    )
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
            "-L", f"dependency={ui.parent / 'deps'}",
            "--extern", f"chaos_sdk={ui.parent / 'libchaos_sdk.rlib'}",
            "--extern", f"home_provider={ui.parent / 'libchaos_module_resource_monitor.rlib'}",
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
    return work, profile, version, asset_dir, info, ap


def build_manual(build, target, ota):
    import sys
    import tempfile
    from installer.package import build_installer_package
    from toolchain.preview import encode_preview
    from toolchain.imagegen import decode_for_verify, encode_i8

    work, profile, version, asset_dir, info, ap = compile_core(build, target, ota)
    root = build.ROOT
    assets = work / "assets"
    elf = work / "chaos_core.elf"
    # A private, short-lived copy keeps the test inputs out of source and dist.
    with tempfile.TemporaryDirectory() as tmp:
        ap_path = Path(tmp) / "vela_ap.bin"
        ap_path.write_bytes(ap)
        for script, args in [
            ("run_p65_firmware_checks.py", []),
            ("run_p65_stock_module_checks.py", [elf]),
        ]:
            subprocess.run(
                [sys.executable, root / "tests" / script, ap_path, *args],
                cwd=root,
                check=True,
            )
    manual = profile["loader"]["manual"]
    installer = profile["installer"]
    for key in ("watchface_title", "container_version"):
        installer[key] = manual[key]
    data = {name: (assets / name).read_bytes() for name in ASSETS}
    data["chaos_core.bin"] = elf.read_bytes()
    payloads = []
    for name, body in data.items():
        digest = hashlib.sha256(body).hexdigest()
        payloads.append(f'  ["{name}"] = {{size={len(body)}, sha256="{digest}"}},')
    props = ap[0x2FEE6C : 0x2FEE6C + 159]
    if not props.startswith(b"ro.build.version=3.100.031\n") or not props.endswith(
        b"ro.sf.lcd_density=320\n"
    ):
        raise ValueError("RW6 build.prop record mismatch")
    source = (root / "loader/watchface/manual.lua").read_text()
    source = build.render_presentation(
        source, version, "p65", profile["firmware_version"]
    )
    for token, value in {
        "ASSET_DIR": json.dumps(asset_dir),
        "BUILD_PROP": json.dumps(hashlib.sha256(props).hexdigest()),
        "PAYLOADS": "{\n" + "\n".join(payloads) + "\n}",
    }.items():
        marker = f"false -- @CHAOS_{token}@"
        if source.count(marker) != 1:
            raise ValueError("Missing manual loader marker " + token)
        source = source.replace(marker, value)
    loader = work / "loader.lua"
    loader.write_text(source)
    resources = []
    for name in ("loader_main.bin", "loader_incompatible.bin", "loader_log.bin"):
        raw = (assets / name).read_bytes()
        if name != "loader_log.bin":
            # Clear the fixed settings caption. The manual build exposes only the log.
            pixels, w, h = decode_for_verify(raw)
            pixels = bytearray(pixels)
            for y in range(412, 462):
                start = (y * w + 36) * 4
                pixels[start : start + 360 * 4] = pixels[start : start + 4] * 360
            raw = encode_i8(bytes(pixels), w, h)[0]
        resources.append((name, raw))
    preview = work / "preview.bin"
    preview.write_bytes(resources[0][1])
    output = work / "chaos-installer.bin"
    info["sha256"] = build.sha256_file(elf)
    info["entry"] = int.from_bytes(data["chaos_core.bin"][24:28], "little")
    report = build_installer_package(
        target,
        profile,
        loader,
        resources + list(data.items()),
        output,
        encode_preview(preview),
    )
    report.update(
        target_id=target,
        mode="manual-registration",
        core_version=version,
        native=True,
        cube=False,
        autostart=False,
        settings_entry=False,
        sha256=build.sha256_file(output),
        ko=info,
        ap_sha256=profile["ap_sha256"],
        ota_sha256=profile["ota_sha256"],
        core_asset_directory=asset_dir,
        home_provider_commit=subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=root / "modules/Chaos-Module-ResourceMonitor", text=True
        ).strip(),
        source_commit=subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=root, text=True
        ).strip(),
        rustc=subprocess.check_output(
            ["rustc", "--version"], cwd=root, text=True
        ).strip(),
        source_dirty=bool(
            subprocess.check_output(
                ["git", "status", "--porcelain", "--untracked-files=no"],
                cwd=root,
                text=True,
            ).strip()
        ),
        verified="host-stock-loader-model",
        device_verified=False,
    )
    dest = root / "dist" / target / "manual"
    dest.mkdir(parents=True, exist_ok=True)
    for path in (loader, elf, output):
        shutil.copy2(path, dest / path.name)
    shutil.copy2(elf, dest / "chaos_core.ko")
    (dest / "build-report.json").write_text(
        json.dumps(report, indent=2, ensure_ascii=False) + "\n"
    )
    return dest / output.name
