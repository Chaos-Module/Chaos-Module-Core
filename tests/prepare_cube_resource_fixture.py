#!/usr/bin/env python3
"""Add deterministic resource entries to a resource-free FileManagement Cube."""

import argparse
from hashlib import sha256
from pathlib import Path
import struct
from zipfile import ZipFile, ZipInfo


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.source.resolve() == args.output.resolve():
        parser.error("output must differ from the source package")
    with ZipFile(args.source) as archive:
        entries = [(item.filename, archive.read(item)) for item in archive.infolist()]
    metadata = dict(entries).get("manifest.cbm", b"")
    if (len(metadata) != 256 or metadata[:4] != b"CBM1"
            or metadata[48:80].split(b"\0", 1)[0] != b"file_management"
            or any(name.startswith("resources/") for name, _ in entries)):
        parser.error("source must be a resource-free CBM1 FileManagement package")

    resources = [
        ("resources/empty/", b""),
        ("resources/maps/inner/地图.txt", "Chaos 资源样本\n".encode("utf-8") * 50),
        ("resources/zero.bin", b""),
    ]
    digest = sha256()
    for path, body in resources:
        name = path.encode("utf-8")
        digest.update(struct.pack("<H", len(name)) + name + struct.pack("<I", len(body)) + body)
    with ZipFile(args.output, "w") as archive:
        for path, body in entries + resources:
            archive.writestr(ZipInfo(path), body + digest.digest() if path == "manifest.cbm" else body)


if __name__ == "__main__":
    main()
