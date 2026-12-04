"""Read and produce bounded Cube module packages for Chaos Core."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import struct
import tempfile
import tomllib

from toolchain.elf_postprocess import DESCRIPTOR_ABI, validate_artifact

MAGIC = b"CHM1"
MAX_IMAGE = 1024 * 1024
MAX_MANIFEST = 4096
MODULE_ID = re.compile(r"[a-z][a-z0-9_]{0,30}")
VERSION = re.compile(r"[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}(?:-[a-zA-Z0-9.-]{1,32})?")


def validate_image(image: bytes, firmware: dict, module_id: str) -> dict:
    if firmware["loader"]["type"] == "n67-staged-owned-buffer":
        from toolchain.n67_loader import validate_module_bundle
        return validate_module_bundle(image, module_id)
    with tempfile.TemporaryDirectory(prefix="chaos-approve-") as directory:
        elf = Path(directory) / "module.elf"
        elf.write_bytes(image)
        return validate_artifact(elf, descriptor_id=module_id)


def validate_manifest(manifest: dict, firmware: dict, image: bytes) -> None:
    module_id = manifest.get("id")
    name = manifest.get("name")
    version = manifest.get("version")
    author = manifest.get("author", "")
    expected = {
        "target_id": firmware["target_id"],
        "ap_sha256": firmware["ap_sha256"],
        "sdk_abi": DESCRIPTOR_ABI,
        "size_bytes": len(image),
        "sha256": hashlib.sha256(image).hexdigest(),
    }
    if (not isinstance(author,str) or len(author.encode("utf-8"))>64
            or any(ord(c)<32 or ord(c)==127 for c in author)
            or not isinstance(module_id, str) or not MODULE_ID.fullmatch(module_id)
            or not isinstance(name, str) or not name.strip() or len(name.encode("utf-8")) > 96
            or any(ord(c) < 32 or ord(c) == 127 for c in name)
            or not isinstance(version, str) or not VERSION.fullmatch(version)
            or not 0 < len(image) <= MAX_IMAGE
            or any(manifest.get(key) != value for key, value in expected.items())):
        raise ValueError("Module package has invalid metadata, target, size or digest")


def unpack_package(path: Path, firmware: dict) -> tuple[dict, bytes]:
    with path.open("rb") as package:
        data = package.read(8 + MAX_MANIFEST + MAX_IMAGE + 1)
    if len(data) < 8 or data[:4] != MAGIC or len(data) > 8 + MAX_MANIFEST + MAX_IMAGE:
        raise ValueError(f"Invalid Chaos module package: {path.name}")
    size, = struct.unpack_from("<I", data, 4)
    if not 0 < size <= MAX_MANIFEST or 8 + size >= len(data):
        raise ValueError("Invalid module package manifest length")
    metadata = json.loads(data[8:8 + size].decode("utf-8"))
    if not isinstance(metadata, dict):
        raise ValueError("Module package manifest must be an object")
    image = data[8 + size:]
    validate_manifest(metadata, firmware, image)
    validate_image(image, firmware, metadata["id"])
    return metadata, image


def create_package(image_path: Path, source_manifest: Path, output: Path, firmware: dict) -> None:
    source = json.loads(source_manifest.read_text(encoding="utf-8"))
    if not isinstance(source, dict) or source.get("target") != firmware["target_id"]:
        raise ValueError("Cube source manifest must match the Core target")
    if not 0 < image_path.stat().st_size <= MAX_IMAGE:
        raise ValueError("Module ELF exceeds the package limit")
    image = image_path.read_bytes()
    metadata = {key: source.get(key) for key in ("id", "name", "version")}
    if "author" in source: metadata["author"] = source["author"]
    metadata.update(
        target_id=firmware["target_id"], ap_sha256=firmware["ap_sha256"],
        sdk_abi=DESCRIPTOR_ABI, size_bytes=len(image), sha256=hashlib.sha256(image).hexdigest(),
    )
    validate_manifest(metadata, firmware, image)
    validate_image(image, firmware, metadata["id"])
    manifest_bytes = json.dumps(metadata, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    output.write_bytes(MAGIC + struct.pack("<I", len(manifest_bytes)) + manifest_bytes + image)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    parser.add_argument("source_manifest", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--target", default="p67-3.101.043")
    args = parser.parse_args()
    profile = Path(__file__).resolve().parents[1] / "firmwares" / args.target / "profile.toml"
    firmware = tomllib.loads(profile.read_text(encoding="utf-8"))
    try:
        create_package(args.image, args.source_manifest, args.output, firmware)
    except (OSError, ValueError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
