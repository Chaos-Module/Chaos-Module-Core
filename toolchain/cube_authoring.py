"""Build a Chaos Cube package from a C or Rust module source and a reviewed target."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import tomllib
from zipfile import ZipFile, ZipInfo

from build import discover_targets, load_target_config
from toolchain.cube_package import inspect_package

ROOT = Path(__file__).resolve().parents[1]
RUST_TARGET = "thumbv8m.main-none-eabi"


def compile_sources(source: Path, output: Path, rust_model: Path | None = None, *,
                    display: tuple[int, int] = (336, 480), n67: bool = False) -> list[Path]:
    """Compile business code only. No target entry point, constructor or packaging."""
    if display not in ((336, 480), (432, 514)):
        raise ValueError(f"Unsupported Cube display {display}")
    width, height = display
    geometry = ["--cfg", f'feature="display-{width}x{height}"']
    if rust_model is not None and (source.suffix != ".c" or rust_model.suffix != ".rs"):
        raise ValueError("Cube rust_model requires a C entry and Rust model")
    library = output / "module.a"
    if source.suffix == ".c":
        library = output / "module.o"
        subprocess.run([
            "clang",f"--target={RUST_TARGET}","-mcpu=cortex-m33","-mthumb","-mfloat-abi=soft",
            "-Oz","-ffreestanding","-fno-builtin","-ffunction-sections","-fdata-sections",
            *(["-DCHAOS_N67_3_1_190"] if n67 else []),
            f"-DCHAOS_DISPLAY_WIDTH={width}", f"-DCHAOS_DISPLAY_HEIGHT={height}",
            "-I",str(ROOT/"sdk/include"),"-c",str(source),"-o",str(library),
        ],cwd=ROOT,check=True)
    elif source.suffix == ".rs":
        sdk = output / "libchaos_sdk.rlib"
        subprocess.run(["rustc","--edition=2021","--crate-type=rlib","--crate-name=chaos_sdk",
            "--target",RUST_TARGET,"-C","opt-level=z","-C","panic=abort",
            str(ROOT/"sdk/src/lib.rs"),"-o",str(sdk)],cwd=ROOT,check=True)
        subprocess.run([
            "rustc", "--edition=2021", "--crate-type=staticlib", "--crate-name=chaos_feature",
            "--target", RUST_TARGET, "--cfg", 'feature="cube"', *geometry, "-C", "opt-level=z",
            "-C", "panic=abort", "-C", "relocation-model=static", "-C", "force-unwind-tables=no",
            "--extern",f"chaos_sdk={sdk}",str(source), "-o", str(library),
        ], cwd=ROOT, check=True)
    else:
        raise ValueError("Cube native source must be .c or .rs")
    inputs = [library]
    if rust_model:
        model = output / "model.a"
        subprocess.run([
            "rustc", "--edition=2021", "--crate-type=staticlib", "--crate-name=cube_model",
            "--target", RUST_TARGET, *geometry, "-C", "opt-level=z", "-C", "panic=abort",
            "-C", "relocation-model=static", "-C", "force-unwind-tables=no",
            "--remap-path-prefix", f"{rust_model.parent}=src", str(rust_model), "-o", str(model),
        ], cwd=ROOT, check=True)
        inputs.append(model)
    return inputs


def native_archive(source: Path, output: Path, firmware: dict, symbols: list[dict],
                   rust_model: Path | None = None) -> bytes:
    if firmware.get("native_ready", True) is not True or not firmware.get("cube_target"):
        raise ValueError("Cube native ABI is not enabled for this firmware")
    device = ROOT / "devices" / firmware["device_id"] / "device.toml"
    display = tomllib.loads(device.read_text(encoding="utf-8"))["display"]
    inputs = compile_sources(source, output, rust_model, display=(display["width"], display["height"]),
                             n67=firmware.get("target_id") == "n67-3.1.190")
    return link_native(inputs, output, firmware, symbols)


def link_native(inputs: list[Path], output: Path, firmware: dict, symbols: list[dict]) -> bytes:
    """Link the target adapter independently for stock loader conformance checks."""
    native = output / "module.ko"
    objects = []
    backend = firmware["loader"]["type"]
    if backend == "nuttx-modlib-elf32-rel" and firmware["device_id"] in ("p67", "p65"):
        explicit = firmware["loader"].get("constructor_discovery") == "elf_entry"
        if explicit != (firmware["target_id"] == "p65-3.100.031"):
            raise ValueError("Wrong native Cube entry convention")
        target = firmware["target_id"]
        values = {symbol["name"]: symbol["address"] for symbol in symbols}
        config = tomllib.loads((ROOT / "firmwares" / target / "abi/io.toml").read_text(encoding="utf-8"))
        if config.get("schema") != 1 or config.get("target_id") != target:
            raise ValueError(f"Cube file IO ABI target/schema mismatch for {target}")
        flag = config.get("o_wronly")
        if type(flag) is not int or not 0 < flag <= 0x40000000 or flag & (flag - 1):
            raise ValueError(f"Invalid Cube O_WRONLY flag for {target}")
        entry = output / "entry.o"
        subprocess.run([
            "clang", f"--target={RUST_TARGET}", "-mcpu=cortex-m33", "-mthumb", "-mfloat-abi=soft",
            "-Oz", "-ffreestanding", "-fno-builtin", "-ffunction-sections", "-fdata-sections",
            f"-DCHAOS_OPEN={values['nuttx_open']}", f"-DCHAOS_WRITE={values['nuttx_write']}",
            f"-DCHAOS_CLOSE={values['nuttx_close']}", f"-DCHAOS_O_WRONLY={config['o_wronly']}",
            *(["-DCHAOS_ELF_ENTRY"] if explicit else []),
            "-c", str(ROOT / "loader/nuttx/cube_entry.c"), "-o", str(entry),
        ], check=True)
        objects = [str(entry), "-u", "chaos_cube_entry"]
        if explicit:
            objects += ["-e", "chaos_cube_entry"]
    elif (firmware["device_id"], backend) != ("n67", "n67-staged-owned-buffer"):
        raise ValueError("Unsupported Cube registration backend")
    subprocess.run([
        shutil.which("ld.lld") or "ld.lld", "-r", "--gc-sections", "-u", "cube_plugin", "-T",
        str(ROOT / "toolchain/module.ld"), "-o", str(native), *objects, *inputs,
    ], check=True)
    return native.read_bytes()


def package(destination: Path, metadata: dict, firmware: dict, native: bytes, icon: bytes, *, resources: dict[str, bytes] | None = None) -> None:
    target = firmware["cube_target"]
    manifest = bytearray(256)
    struct.pack_into("<4sHHII", manifest, 0, b"CBM1", 1, 1, metadata["version_code"], 1)
    manifest[16:48] = bytes.fromhex(firmware["ap_sha256"])
    for offset, width, value in (
        (48, 32, metadata["id"]), (80, 64, metadata["name"]),
        (144, 16, metadata["version"]), (160, 32, target),
    ):
        data = value.encode("utf-8")
        if not 0 < len(data) < width:
            raise ValueError(f"Cube manifest field exceeds its byte limit: {value!r}")
        manifest[offset:offset + len(data)] = data
    manifest[192:224] = sha256(native).digest()
    manifest[224:256] = sha256(icon).digest()
    resource_entries=sorted((resources or {}).items())
    if resource_entries:
        digest=sha256()
        for name,body in resource_entries:
            parts=Path(name).parts
            if (not name.startswith("resources/") or ".." in parts or "\\" in name
                    or any(char.isspace() for char in name) or len(name.encode())>128):
                raise ValueError("Invalid Cube authoring resource path")
            encoded=name.encode();digest.update(struct.pack("<H",len(encoded)));digest.update(encoded)
            digest.update(struct.pack("<I",len(body)));digest.update(body)
        manifest.extend(digest.digest())
    readable = {"schema": 1, **metadata, "abi": 1, "target": target, "permissions": "full",
                "icon": "icon.bin", "module": "module.ko"}
    with ZipFile(destination, "w", allowZip64=False) as archive:
        for name, data in (
            ("manifest.cbm", manifest), ("icon.bin", icon), ("module.ko", native),
            ("manifest.json", json.dumps(readable, ensure_ascii=False, indent=2).encode("utf-8")),
        ):
            entry = ZipInfo(name, date_time=(2025, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o100644 << 16
            archive.writestr(entry, data)
        for name,data in resource_entries:
            entry=ZipInfo(name,date_time=(2025,1,1,0,0,0));entry.create_system=3
            entry.external_attr=0o100644<<16;archive.writestr(entry,data)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True, choices=discover_targets())
    parser.add_argument("--source", required=True, type=Path)
    parser.add_argument("--rust-model", type=Path)
    parser.add_argument("--manifest", required=True, type=Path)
    parser.add_argument("--icon", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    _, firmware, symbols = load_target_config(args.target)
    metadata = json.loads(args.manifest.read_text(encoding="utf-8"))
    with tempfile.TemporaryDirectory(prefix="chaos-cube-authoring-") as directory:
        work = Path(directory)
        native = native_archive(args.source.resolve(), work, firmware, symbols,
                                args.rust_model.resolve() if args.rust_model else None)
        built = work / "module.cube"
        package(built, metadata, firmware, native, args.icon.read_bytes())
        report = inspect_package(built, firmware)
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_bytes(built.read_bytes())
    print(json.dumps(report, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
