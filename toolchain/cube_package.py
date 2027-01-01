"""Inspect native Cube packages against the public CBM1 and ELF contracts."""

from hashlib import sha256
from io import BytesIO
from pathlib import Path
import re
import stat
import struct
import zipfile


MAX_PACKAGE = 4 * 1024 * 1024
MANDATORY_FILES = {"manifest.cbm", "icon.bin", "module.ko"}
N67_PLAN = "module.n67b"
ROOT_FILES = MANDATORY_FILES | {"manifest.json", N67_PLAN}
PACKAGE_ID = re.compile(r"[a-z][a-z0-9_-]{0,30}")
VERSION = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9.-]+)?")
RESERVED_IDS = {"archive", "modules", "plugin"}
ZIP_END = struct.Struct("<4s4H2IH")
ZIP_LOCAL = struct.Struct("<4s5H3I2H")
ARM_ELF_HEADER = struct.Struct("<16sHHIIIIIHHHHHH")
ELF_SECTION = struct.Struct("<10I")
ALLOWED_RELOCS = {0, 2, 10, 30, 38, 42, 47, 48}
N67_RELOCS = {2, 3, 10, 30, 47, 48}


def _expect(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def _field(source: bytes, start: int, size: int) -> str:
    field = source[start:start + size]
    value, separator, padding = field.partition(b"\0")
    _expect(bool(value and separator) and not any(padding), "Invalid CBM1 string padding")
    text = value.decode("utf-8")
    _expect(all(not (ord(char) < 32 or ord(char) == 127) for char in text),
            "Invalid control character in CBM1")
    return text


def _manifest(body: bytes, firmware: dict) -> dict:
    _expect(len(body) in (256, 288), "Invalid CBM1 manifest length")
    magic, schema, abi, sequence, permissions = struct.unpack_from("<4sHHII", body)
    _expect((magic, schema, abi, permissions) == (b"CBM1", 1, 1, 1) and sequence > 0,
            "Unsupported Cube manifest schema, ABI, version code or permissions")
    target = _field(body, 160, 32)
    _expect(target == firmware["cube_target"] and body[16:48].hex() == firmware["ap_sha256"],
            "Cube package firmware or AP fingerprint does not match the selected target")
    identifier = _field(body, 48, 32)
    name = _field(body, 80, 64)
    version = _field(body, 144, 16)
    _expect(bool(PACKAGE_ID.fullmatch(identifier) and identifier not in RESERVED_IDS),
            "Invalid Cube package ID")
    _expect(bool(VERSION.fullmatch(version)), "Invalid Cube package version")
    return {
        "id": identifier,
        "name": name,
        "version": version,
        "version_code": sequence,
        "abi": abi,
        "target": target,
        "ap_sha256": body[16:48].hex(),
    }


def _entry_name(info: zipfile.ZipInfo) -> tuple[str, ...]:
    name = info.orig_filename
    _expect(name == info.filename and len(name.encode("utf-8")) <= 128
            and "\\" not in name and ":" not in name
            and all(not char.isspace() and ord(char) >= 32 and ord(char) != 127 for char in name),
            "Invalid Cube ZIP entry name")
    parts = tuple(name.removesuffix("/").split("/"))
    _expect(len(parts) <= 9 and all(part and part not in (".", "..") for part in parts),
            "Unsafe Cube ZIP path")
    _expect((len(parts) == 1 and name in ROOT_FILES) or parts[0] == "resources",
            f"Unexpected Cube ZIP entry: {name}")
    _expect(name != "resources", "Cube resources must be a directory")
    mode = stat.S_IFMT(info.external_attr >> 16)
    _expect(mode in (0, stat.S_IFDIR if info.is_dir() else stat.S_IFREG),
            f"Unsupported Cube ZIP entry type: {name}")
    return parts


def _local_end(data: bytes, info: zipfile.ZipInfo, offset: int, directory_offset: int) -> int:
    _expect(info.header_offset == offset and offset + ZIP_LOCAL.size <= directory_offset,
            "Invalid Cube ZIP local entry offset")
    magic, version, flags, method, _, _, crc, packed, size, name_size, extra = (
        ZIP_LOCAL.unpack_from(data, offset)
    )
    name = info.filename.encode("utf-8")
    begin = offset + ZIP_LOCAL.size
    end = begin + name_size + size
    _expect(magic == b"PK\x03\x04" and version == info.extract_version
            and flags == info.flag_bits and flags & ~0x800 == 0
            and method == info.compress_type == zipfile.ZIP_STORED
            and crc == info.CRC and packed == size == info.file_size == info.compress_size
            and extra == 0 and not info.extra and not info.comment
            and name_size == len(name) and data[begin:begin + name_size] == name
            and end <= directory_offset, "Inconsistent or unsupported Cube ZIP entry")
    return end


def _read_zip(data: bytes) -> tuple[dict, bytes, list[dict], dict]:
    _expect(ZIP_END.size <= len(data) <= MAX_PACKAGE, "Invalid Cube package length")
    footer = len(data) - ZIP_END.size
    magic, disk, central_disk, entries_disk, entries, size, central, comment = ZIP_END.unpack_from(data, footer)
    _expect(magic == b"PK\x05\x06" and disk == central_disk == comment == 0
            and entries_disk == entries and central + size == footer and size >= 46 * entries,
            "Unsupported Cube ZIP end record")
    root = {}
    resources = sha256()
    entries_for_deployment = []
    root_offsets = {}
    offset = 0
    central_size = 0
    previous = None
    seen = {}
    with zipfile.ZipFile(BytesIO(data)) as archive:
        infos = archive.infolist()
        _expect(len(infos) == entries, "Cube ZIP entry count mismatch")
        for info in infos:
            key = _entry_name(info)
            _expect(key not in seen and all(seen.get(key[:i], True) for i in range(1, len(key))),
                    f"Duplicate or conflicting Cube path: {info.filename}")
            seen[key] = info.is_dir()
            offset = _local_end(data, info, offset, central)
            name = info.filename.encode("utf-8")
            central_size += 46 + len(name)
            body = archive.read(info)
            if key[0] != "resources":
                _expect(previous is None, "Cube root files must precede resources")
                root[info.filename] = body
                root_offsets[info.filename] = offset - len(body)
            else:
                _expect(previous is None or previous < key, "Cube resources are out of order")
                _expect(not info.is_dir() or not body, "Cube directory entry contains data")
                previous = key
                resources.update(struct.pack("<H", len(name)))
                resources.update(name)
                resources.update(struct.pack("<I", len(body)))
                resources.update(body)
                resource = {"path": info.filename.removesuffix("/")}
                if not info.is_dir():
                    resource.update(offset=offset - len(body), size_bytes=len(body),
                                    sha256=sha256(body).hexdigest())
                entries_for_deployment.append(resource)
    _expect(offset == central and central_size == size, "Unaccounted data in Cube ZIP")
    _expect(MANDATORY_FILES <= root.keys(), "A required Cube ZIP entry is missing")
    _expect(len(root.get("manifest.json", b"")) <= 4096, "Cube readable manifest is too large")
    return root, resources.digest(), entries_for_deployment, root_offsets


def _deployment_resources(entries: list[dict]) -> list[dict]:
    """Emit directories before their children, including omitted ZIP parents."""
    resources = {}
    for entry in entries:
        parts = entry["path"].split("/")
        for depth in range(1, len(parts)):
            directory = "/".join(parts[:depth])
            resources.setdefault(directory, {"path": directory})
        resources[entry["path"]] = entry
    return list(resources.values())


def _validate_icon(icon: bytes) -> None:
    _expect(len(icon) == 12 + 90 * 90 * 4, "Invalid Cube icon length")
    _expect(struct.unpack_from("<IHHI", icon) == (0x1019, 90, 90, 360),
            "Invalid Cube icon format, dimensions or stride")
    for y in range(90):
        for x in range(90):
            if (2 * x - 89) ** 2 + (2 * y - 89) ** 2 > 90 ** 2:
                _expect(icon[15 + (y * 90 + x) * 4] == 0, "Cube icon has opaque pixels outside its circle")


def _validate_elf(image: bytes, *, staged: bool = False, explicit: bool = False) -> int:
    _expect(not (staged and explicit), "Conflicting Cube entry conventions")
    _expect(len(image) >= ARM_ELF_HEADER.size, "Cube module ELF is truncated")
    ident, kind, machine, version, _, program, table, flags, header_size, _, programs, section_size, count, names = (
        ARM_ELF_HEADER.unpack_from(image)
    )
    _expect(ident[:7] == b"\x7fELF\x01\x01\x01" and (kind, machine, version) == (1, 40, 1)
            and flags >> 24 == 5 and flags & 0x400 == 0 and program == programs == 0
            and header_size == ARM_ELF_HEADER.size and section_size == ELF_SECTION.size
            and 1 <= count <= 256 and 0 < names < count and table >= header_size
            and table + count * section_size <= len(image), "Invalid Cube ARM ELF header")
    sections = [ELF_SECTION.unpack_from(image, table + n * section_size) for n in range(count)]
    _expect(sections[0] == (0,) * 10 and sections[names][1] == 3, "Invalid Cube ELF section table")
    supported_relocations = N67_RELOCS if staged else ALLOWED_RELOCS
    has_code = has_constructor = has_symbols = False
    for section in sections[1:]:
        _, section_type, section_flags, _, start, size, link, info, alignment, entry_size = section
        _expect(section_type == 8 or start <= len(image) and size <= len(image) - start,
                "Cube ELF section is outside the image")
        _expect(alignment == 0 or alignment & (alignment - 1) == 0, "Invalid Cube ELF alignment")
        has_code |= section_type != 8 and section_flags & 6 == 6 and size > 0
        if section_type == 14:
            if staged or explicit:
                _expect(size == 0, "This target must not contain constructors")
            else:
                _expect(section_flags & 3 == 3 and size >= 4 and size % 4 == 0,
                        "Invalid Cube constructor array")
                has_constructor = True
        if section_type == 2:
            _expect(entry_size == 16 and size >= 16 and size % 16 == 0 and 0 < link < count
                    and sections[link][1] == 3, "Invalid Cube ELF symbol table")
            _validate_symbols(image, sections, section)
            has_symbols = True
        _expect(section_type != 4, "Cube ELF uses unsupported RELA relocations")
        if section_type == 9:
            _expect(entry_size == 8 and size % 8 == 0 and 0 < link < count and 0 < info < count
                    and sections[link][1] == 2 and sections[info][2] & 2,
                    "Invalid Cube ELF relocation section")
            symbols = sections[link][5] // 16
            for offset, relocation in struct.iter_unpack("<II", image[start:start + size]):
                kind = relocation & 255
                _expect(kind in supported_relocations and relocation >> 8 < symbols
                        and (kind == 0 or offset + 4 <= sections[info][5]),
                        "Unsupported or out-of-range Cube ELF relocation")
    _expect(has_code and has_symbols and (staged or explicit or has_constructor), "Incomplete Cube ELF native module")
    if explicit:
        from toolchain.elf_postprocess import validate_explicit_entry
        validate_explicit_entry(image, "chaos_cube_entry")
    return count


def _validate_symbols(image: bytes, sections: list[tuple], section: tuple) -> None:
    start, size, link = section[4:7]
    string_start, string_size = sections[link][4:6]
    _expect(string_start + string_size <= len(image) and string_size > 0
            and image[string_start] == image[string_start + string_size - 1] == 0,
            "Invalid Cube ELF symbol strings")
    _expect(image[start:start + 16] == bytes(16), "Invalid Cube ELF null symbol")
    for name, _, _, _, _, index in struct.iter_unpack("<IIIBBH", image[start + 16:start + size]):
        _expect(name < string_size and (0 < index < len(sections) or index == 0xFFF1),
                "Undefined or invalid Cube ELF symbol")


def inspect_package(path: Path, firmware: dict) -> dict:
    """Validate without extracting or executing files and return package identity."""
    report, _ = read_verified_package(path, firmware)
    return report


def read_verified_package(path: Path, firmware: dict) -> tuple[dict, bytes]:
    data = _read_package(path)
    report, _ = _inspect_contents(data, firmware)
    return report, data


def prepare_device_package(path: Path, firmware: dict, *,
                           expected_sha256: str | None = None) -> tuple[dict, bytes]:
    """Include the derived N67 load image in the package sent to the device."""
    data = _read_package(path)
    if expected_sha256 is not None:
        _expect(sha256(data).hexdigest() == expected_sha256, "Official Cube digest mismatch")
    report, plan = _inspect_contents(data, firmware)
    if plan is None or "deployment" in report:
        return report, data

    prepared = BytesIO()
    with zipfile.ZipFile(BytesIO(data)) as source, zipfile.ZipFile(prepared, "w") as output:
        output.writestr(zipfile.ZipInfo(N67_PLAN), plan)
        for entry in source.infolist():
            output.writestr(zipfile.ZipInfo(entry.filename), source.read(entry))
    package = prepared.getvalue()
    source_digest = report["package_sha256"]
    report, _ = _inspect_contents(package, firmware)
    # Authorization is pinned to exactly the bytes read above. Only the
    # validated, freshly derived N67 deployment receives this provenance.
    report["source_package_sha256"] = source_digest
    return report, package


def _read_package(path: Path) -> bytes:
    with path.open("rb") as file:
        return file.read(MAX_PACKAGE + 1)


def _inspect_contents(data: bytes, firmware: dict) -> tuple[dict, bytes | None]:
    _expect(bool(firmware.get("cube_target")), "Cube packages are not enabled for the selected target")
    try:
        root, resource_digest, resources, root_offsets = _read_zip(data)
    except (zipfile.BadZipFile, NotImplementedError, RuntimeError, UnicodeError) as exc:
        raise ValueError(f"Invalid Cube ZIP: {exc}") from exc
    body = root["manifest.cbm"]
    manifest = _manifest(body, firmware)
    icon, module = root["icon.bin"], root["module.ko"]
    _expect(body[192:224] == sha256(module).digest() and body[224:256] == sha256(icon).digest(),
            "Cube module or icon SHA-256 mismatch")
    _expect((resources and body[256:] == resource_digest)
            or (not resources and len(body) == 256), "Cube resource SHA-256 mismatch")
    _validate_icon(icon)
    staged = firmware.get("loader", {}).get("type") == "n67-staged-owned-buffer"
    _expect(staged or N67_PLAN not in root, "N67 load plan is not valid for this Cube target")
    explicit = firmware.get("loader", {}).get("constructor_discovery") == "elf_entry"
    sections = _validate_elf(module, staged=staged, explicit=explicit)
    load_report = {}
    bundle = None
    if staged:
        from toolchain.n67_loader import AP_SHA256, EntryKind, build_bundle, validate_cube_bundle

        _expect(body[16:48] == AP_SHA256, "N67 Cube load plan requires the verified AP identity")
        bundle, _ = build_bundle(module, "cube_plugin", entry_kind=EntryKind.CUBE_MODULE)
        load_report["native_load_plan"] = validate_cube_bundle(bundle, manifest["id"])
        if N67_PLAN in root:
            _expect(root[N67_PLAN] == bundle, "N67 load plan does not match the verified module ELF")
            load_report["deployment"] = {
                "offset": root_offsets[N67_PLAN],
                "size_bytes": len(bundle),
                "sha256": sha256(bundle).hexdigest(),
            }
    return {
        **manifest,
        "core_target": firmware["target_id"],
        "package_sha256": sha256(data).hexdigest(),
        "module_sha256": body[192:224].hex(),
        "size_bytes": len(data),
        "module_offset": root_offsets["module.ko"],
        "module_bytes": len(module),
        "elf_sections": sections,
        "resource_entries": len(resources),
        "resources": _deployment_resources(resources),
        **load_report,
    }, bundle
