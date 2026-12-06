"""Experimental ARM ET_REL -> checked, position-independent load plan.

Apache-2.0. Independently written from AAELF32 relocation rules and this
repository's ELF contract. No restricted loader implementation is an input.
This is a per-loading-unit transport, not a new module SDK or package ABI.
"""

import argparse
import hashlib
import struct
import subprocess
import shutil
import zlib
from enum import IntEnum
from pathlib import Path

MAGIC = b"CHN67B01"
AP_SHA256 = bytes.fromhex("3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f")
HEADER = struct.Struct("<8s32s10I")
FIXUP = struct.Struct("<III")
MAX_IMAGE = 2 * 1024 * 1024


class EntryKind(IntEnum):
    BOOTSTRAP = 0
    LEGACY_MODULE = 1
    CUBE_MODULE = 2

    @property
    def descriptor_size(self) -> int:
        return {EntryKind.BOOTSTRAP: 0, EntryKind.LEGACY_MODULE: 48, EntryKind.CUBE_MODULE: 40}[self]


def _validate_module_image(data: bytes, kind: EntryKind) -> tuple:
    if len(data) < HEADER.size:
        raise ValueError("truncated N67 module bundle")
    magic, identity, version, header_size, size, count, entry, image_sum, plan_sum, total, mode, reserved = HEADER.unpack_from(data)
    if (magic != MAGIC or identity != AP_SHA256 or version != 1 or header_size != 80
            or mode != kind or reserved or total != len(data) or total > 1024 * 1024
            or size > MAX_IMAGE or entry % 4 or entry + kind.descriptor_size > size
            or 80 + size + count * 12 != total):
        raise ValueError("invalid N67 module header/target/descriptor")
    image, plan = data[80:80 + size], data[80 + size:]
    if zlib.adler32(image) != image_sum or zlib.adler32(plan) != plan_sum:
        raise ValueError("N67 module checksum mismatch")
    previous = 0
    fixups = {}
    for site, value, relocation in struct.iter_unpack("<III", plan):
        if site & 1 or site < previous or site > size - 4 or relocation not in (2, 47, 48) or value > 0xFFFFFFFF - 0x3DFF0000:
            raise ValueError("invalid N67 module fixup")
        if relocation != 2:
            instruction, = struct.unpack_from("<I", image, site)
            if instruction & 0xFBF0 != (0xF240 if relocation == 47 else 0xF2C0) or instruction & 0x80000000:
                raise ValueError("invalid N67 module MOV fixup")
        previous = site + 4
        fixups[site] = (value, relocation)
    return image, entry, fixups


def validate_module_bundle(data: bytes, module_id: str) -> dict:
    """Check the legacy descriptor transport before approving its exact digest."""
    image, entry, fixups = _validate_module_image(data, EntryKind.LEGACY_MODULE)
    if (entry != 0 or struct.unpack_from("<II", image) != (48, 2)
            or image[8:40] != module_id.encode().ljust(32, b"\0")):
        raise ValueError("N67 module descriptor ID/ABI mismatch")
    for site in (40, 44):
        value, = struct.unpack_from("<I", image, site)
        if not value & 1 or not 48 <= value & ~1 < len(image) or fixups.get(site) != (value, 2):
            raise ValueError("invalid N67 module callback")
    return {"format": "experimental-flatbundle-module-v1", "image_bytes": len(image),
            "runtime_fixups": len(fixups), "size_bytes": len(data)}


def validate_cube_bundle(data: bytes, module_id: str) -> dict:
    """Validate the CBA1 descriptor within the bounded N67 load image."""
    image, entry, fixups = _validate_module_image(data, EntryKind.CUBE_MODULE)
    size, magic, abi, name, pages, *callbacks = struct.unpack_from("<I4s8I", image, entry)
    identifier = module_id.encode("ascii") + b"\0"
    if ((size, magic, abi) != (EntryKind.CUBE_MODULE.descriptor_size, b"CBA1", 1)
            or fixups.get(entry + 12) != (name, 2) or image[name:name + len(identifier)] != identifier):
        raise ValueError("N67 Cube descriptor ID/ABI mismatch")
    callbacks = _cube_callbacks(pages, callbacks)
    if len(callbacks) == 2 and any(entry + site in fixups for site in (28, 32, 36)):
        raise ValueError("N67 Cube module without pages relocates page callbacks")
    for index, value in enumerate(callbacks):
        code = value & ~1
        if (not value & 1 or code + 2 > len(image) or entry <= code < entry + size
                or fixups.get(entry + 20 + 4 * index) != (value, 2)):
            raise ValueError("invalid N67 Cube callback")
    return {"format": "experimental-n67-cube-load-plan", "entry_offset": entry,
            "image_bytes": len(image), "runtime_fixups": len(fixups), "size_bytes": len(data)}


def _cube_callbacks(pages: int, callbacks: tuple | list) -> tuple | list:
    count = pages & 0x1FFFFFFF
    if pages & (1 << 29) and not pages & (1 << 31):
        raise ValueError("N67 Cube file actions require the directory extension")
    if count == 0:
        if pages != 1 << 30 or any(callbacks[2:]):
            raise ValueError("Invalid N67 Cube descriptor without pages")
        return callbacks[:2]
    if count > 256:
        raise ValueError("Invalid N67 Cube page count")
    return callbacks


def _slice(data, start, size):
    if start < 0 or size < 0 or start + size > len(data):
        raise ValueError("ELF range exceeds file")
    return data[start:start + size]


def _string(data, offset):
    if not 0 <= offset < len(data) or b"\0" not in data[offset:]:
        raise ValueError("unterminated ELF string")
    return data[offset:data.index(0, offset)].decode("utf-8", "strict")


def _signed(value, bits):
    return value - (1 << bits) if value & (1 << (bits - 1)) else value


def _mov_immediate(h1, h2):
    return ((h1 & 15) << 12) | (((h1 >> 10) & 1) << 11) | (((h2 >> 12) & 7) << 8) | (h2 & 255)


def _encode_mov(h1, h2, value):
    return ((h1 & ~0x040F) | (((value >> 11) & 1) << 10) | ((value >> 12) & 15),
            (h2 & ~0x70FF) | (((value >> 8) & 7) << 12) | (value & 255))


def build_bundle(data: bytes, entry_symbol: str, *,
                 entry_kind: EntryKind = EntryKind.BOOTSTRAP) -> tuple[bytes, dict]:
    """Reject unsupported ELF features instead of guessing their semantics."""
    if len(data) < 52 or data[:7] != b"\x7fELF\x01\x01\x01":
        raise ValueError("expected ELF32 little-endian v1")
    kind, machine, version = struct.unpack_from("<HHI", data, 16)
    shoff, = struct.unpack_from("<I", data, 32)
    ehsize, phsize, phnum, shsize, shnum, names_index = struct.unpack_from("<6H", data, 40)
    if (kind, machine, version, ehsize, phnum, shsize) != (1, 40, 1, 52, 0, 40):
        raise ValueError("expected ARM ET_REL with ordinary section headers")
    if not 0 < names_index < shnum or shnum > 1024:
        raise ValueError("invalid section count/string table")
    _slice(data, shoff, shnum * shsize)
    sections = [dict(zip(("name", "type", "flags", "addr", "offset", "size", "link", "info", "align", "entsize"),
                         struct.unpack_from("<10I", data, shoff + i * 40))) for i in range(shnum)]
    names = sections[names_index]
    names = _slice(data, names["offset"], names["size"])
    image = bytearray()
    bases = {}
    for i, sec in enumerate(sections):
        sec["label"] = _string(names, sec["name"])
        if not sec["flags"] & 2:
            continue
        if entry_kind == EntryKind.CUBE_MODULE and sec["type"] == 14 and sec["size"]:
            raise ValueError("N67 Cube modules must not contain constructors")
        # MERGE/STRINGS and GNU_RETAIN affect the link, not the mapped bytes.
        if sec["type"] not in (1, 8, 14) or sec["flags"] & ~(7 | 0x10 | 0x20 | 0x200000):
            raise ValueError("unsupported allocated section: " + sec["label"])
        alignment = sec["align"] or 1
        if alignment > 32 or alignment & (alignment - 1):
            raise ValueError("unsupported section alignment")
        base = (len(image) + alignment - 1) & -alignment
        if base + sec["size"] > MAX_IMAGE:
            raise ValueError("image exceeds memory budget")
        bases[i] = base
        image.extend(bytes(base + sec["size"] - len(image)))
        if sec["type"] != 8:
            image[base:base + sec["size"]] = _slice(data, sec["offset"], sec["size"])
    if not image:
        raise ValueError("empty load image")
    symbols = {}
    entry = None
    for i, sec in enumerate(sections):
        if sec["type"] != 2:
            continue
        if sec["entsize"] != 16 or sec["size"] % 16 or not 0 < sec["link"] < shnum:
            raise ValueError("invalid symbol table")
        strings = sections[sec["link"]]
        strings = _slice(data, strings["offset"], strings["size"])
        raw = _slice(data, sec["offset"], sec["size"])
        table = []
        for off in range(0, len(raw), 16):
            name, value, size, info, other, section = struct.unpack_from("<IIIBBH", raw, off)
            label = _string(strings, name)
            relative = section in bases
            if relative:
                if (value & ~int(info & 15 == 2)) + size > sections[section]["size"]:
                    raise ValueError("symbol exceeds section: " + label)
                value += bases[section]
            elif section != 0xFFF1 and off and info & 15 not in (3, 4):
                raise ValueError("undefined/unallocated symbol: " + label)
            table.append((value, relative, info & 15, section))
            if label == entry_symbol:
                if entry_kind == EntryKind.BOOTSTRAP:
                    valid_entry = info & 15 == 2 and value & 1 and sections[section]["flags"] & 4
                else:
                    flags = sections[section]["flags"]
                    expected_section = flags & 4 if entry_kind == EntryKind.LEGACY_MODULE else not flags & 1
                    valid_entry = info & 15 == 1 and value % 4 == 0 and size == entry_kind.descriptor_size and expected_section
                if entry is not None or not relative or not valid_entry:
                    raise ValueError("entry must be a unique allocated descriptor or Thumb function")
                entry = value
        symbols[i] = table
    if entry is None:
        raise ValueError("missing entry symbol: " + entry_symbol)
    plans = []
    occupied = set()
    counts = {}
    for sec in sections:
        if sec["type"] == 4 and sec["info"] in bases:
            raise ValueError("RELA is unsupported")
        if sec["type"] != 9 or sec["info"] not in bases:
            continue
        if sec["entsize"] != 8 or sec["size"] % 8 or sec["link"] not in symbols:
            raise ValueError("invalid REL table")
        table = symbols[sec["link"]]
        raw = _slice(data, sec["offset"], sec["size"])
        for off in range(0, len(raw), 8):
            offset, info = struct.unpack_from("<II", raw, off)
            relocation, index = info & 255, info >> 8
            if index >= len(table) or offset + 4 > sections[sec["info"]]["size"]:
                raise ValueError("relocation exceeds section/symbol table")
            place = bases[sec["info"]] + offset
            if place & 1 or any(p in occupied for p in range(place, place + 4)):
                raise ValueError("unaligned/overlapping relocation")
            occupied.update(range(place, place + 4))
            target, relative, symbol_type, section = table[index]
            if section == 0:
                raise ValueError("undefined relocation target")
            counts[relocation] = counts.get(relocation, 0) + 1
            if relocation in (2, 3):
                addend, = struct.unpack_from("<I", image, place)
                if relocation == 3 and not relative:
                    raise ValueError("absolute-symbol REL32 requires a runtime negative-base patch")
                value = (target + addend - (place if relocation == 3 else 0)) & 0xFFFFFFFF
                struct.pack_into("<I", image, place, value)
                if relative and relocation == 2:
                    plans.append((place, value, 2))
            elif relocation in (47, 48):
                h1, h2 = struct.unpack_from("<HH", image, place)
                if h1 & 0xFBF0 != {47: 0xF240, 48: 0xF2C0}[relocation] or h2 & 0x8000:
                    raise ValueError("MOV relocation has wrong instruction")
                addend = _signed(_mov_immediate(h1, h2), 16)
                thumb = symbol_type == 2 and bool(target & 1)
                value = (((target & ~1 if thumb else target) + addend) | int(thumb)) & 0xFFFFFFFF
                immediate = value & 0xFFFF if relocation == 47 else value >> 16
                struct.pack_into("<HH", image, place, *_encode_mov(h1, h2, immediate))
                if relative:
                    plans.append((place, value, relocation))
            elif relocation in (10, 30):
                if not relative or not target & 1:
                    raise ValueError("Thumb branch target must be local Thumb code")
                h1, h2 = struct.unpack_from("<HH", image, place)
                if h1 & 0xF800 != 0xF000 or h2 & 0xD000 != (0xD000 if relocation == 10 else 0x9000):
                    raise ValueError("branch relocation has wrong instruction")
                sign = (h1 >> 10) & 1
                i1, i2 = 1 ^ ((h2 >> 13) & 1) ^ sign, 1 ^ ((h2 >> 11) & 1) ^ sign
                addend = _signed((sign << 24) | (i1 << 23) | (i2 << 22) | ((h1 & 1023) << 12) | ((h2 & 2047) << 1), 25)
                delta = (target & ~1) + addend - place
                if delta & 1 or not -(1 << 24) <= delta < (1 << 24):
                    raise ValueError("Thumb branch is out of range")
                sign, i1, i2 = (delta >> 24) & 1, (delta >> 23) & 1, (delta >> 22) & 1
                h1 = (h1 & 0xF800) | sign << 10 | (delta >> 12) & 1023
                h2 = (h2 & 0xD000) | (1 ^ i1 ^ sign) << 13 | (1 ^ i2 ^ sign) << 11 | (delta >> 1) & 2047
                struct.pack_into("<HH", image, place, h1, h2)
            else:
                raise ValueError(f"unsupported relocation {relocation}")
    # Runtime validates strictly increasing nonoverlapping fixups before writing.
    plans.sort()
    if entry_kind == EntryKind.CUBE_MODULE:
        executable = [(base, base + sections[index]["size"]) for index, base in bases.items()
                      if sections[index]["flags"] & 4]
        page_count, *callbacks = struct.unpack_from("<6I", image, entry + 16)
        callbacks = _cube_callbacks(page_count, callbacks)
        if not all(address & 1 and any(start <= address & ~1 and (address & ~1) + 2 <= end
                                       for start, end in executable) for address in callbacks):
            raise ValueError("N67 Cube callbacks must point to allocated Thumb code")
    plan = b"".join(FIXUP.pack(*item) for item in plans)
    size = HEADER.size + len(image) + len(plan)
    header = HEADER.pack(MAGIC, AP_SHA256, 1, HEADER.size, len(image), len(plans), entry,
                         zlib.adler32(image), zlib.adler32(plan), size, entry_kind, 0)
    return header + image + plan, {"format": "experimental-flatbundle-v1", "entry_symbol": entry_symbol,
        "entry_offset": entry, "image_bytes": len(image), "runtime_fixups": len(plans),
        "relocations": counts, "input_sha256": hashlib.sha256(data).hexdigest(),
        "device_status": "not-tested", "trusted_release": False}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--entry", required=True, help="NSH-safe bootstrap function; no LVGL calls")
    args = parser.parse_args()
    bundle, report = build_bundle(args.elf.read_bytes(), args.entry)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(bundle)
    print(report)


def stage_bytes(data: bytes) -> bytes:
    """Extract one linked ROPI code/constant section; reject runtime fixups/data."""
    if len(data) < 52 or data[:7] != b"\x7fELF\x01\x01\x01":
        raise ValueError("N67 stage requires ELF32 little-endian v1")
    kind, machine, version, entry = struct.unpack_from("<HHII", data, 16)
    shoff, = struct.unpack_from("<I", data, 32)
    shsize, shnum = struct.unpack_from("<HH", data, 46)
    if (kind, machine, version, entry, shsize) != (2, 40, 1, 1, 40) or not 0 < shnum <= 1024:
        raise ValueError("N67 stage requires ARM ET_EXEC and Thumb entry offset zero")
    _slice(data, shoff, shnum * shsize)
    sections = [struct.unpack_from("<10I", data, shoff + i * shsize) for i in range(shnum)]
    if any(section[1] in (4, 9) and section[5] for section in sections):
        raise ValueError("N67 stage cannot contain unresolved relocations")
    allocated = [section for section in sections if section[2] & 2 and section[5]]
    # LLD propagates MERGE/STRINGS from the constant strings merged into .text.
    # Those flags describe linker processing; WRITE, TLS and other flags fail.
    if len(allocated) != 1:
        raise ValueError("N67 stage requires a single code/constants section")
    section = allocated[0]
    if (section[1], section[2] & ~0x30, section[3]) != (1, 6, 0):
        raise ValueError("N67 stage must contain code/constants only")
    return _slice(data, section[4], section[5])


def build_runtime(output: Path) -> tuple[dict[str, bytes], dict]:
    """Build this target's freestanding stages and render its Lua backend.

    Stage relocation/coherency is tested separately. Returned files are internal
    test inputs, never proof that cache/MPU behavior passed on physical hardware.
    """
    root = Path(__file__).resolve().parents[1]
    source = root / 'loader/n67'
    output.mkdir(parents=True, exist_ok=True)
    clang = shutil.which('clang')
    llvm = Path('/opt/homebrew/opt/llvm/bin')
    if llvm.joinpath('clang').exists():
        clang = str(llvm / 'clang')
    if not clang:
        raise ValueError('N67 runtime needs clang/lld')
    resources = {}
    sizes = {}
    for stage in (0, 1):
        elf = output / f'stage{stage}.elf'
        binary = output / f'stage{stage}.bin'
        command = [clang, '--target=armv8m.main-none-eabi', '-mcpu=cortex-m33', '-mthumb',
                   '-mfloat-abi=soft', '-Oz', '-fropi', '-ffreestanding', '-fno-builtin',
                   '-fno-stack-protector', '-ffunction-sections', '-fdata-sections',
                   '-nostdlib', '-fuse-ld=lld', '-Wl,--gc-sections',
                   '-Wl,-T,'+str(source/'stage.ld'), '-Wl,-e,chaos_n67_stage'+str(stage),
                   '-I'+str(source), str(source/'stage.c')]
        if stage == 0:
            command += ['-DCHAOS_STAGE0=1']
        else:
            command += [str(source/'bundle.c')]
        subprocess.run(command + ['-o', str(elf)], check=True)
        body = stage_bytes(elf.read_bytes())
        if not body or len(body) > (4096 if stage == 0 else 16384):
            raise ValueError('N67 stage exceeds its owned memory budget')
        binary.write_bytes(body)
        sizes['stage'+str(stage)] = len(body)
        resources['stage'+str(stage)] = body
    template = (source/'backend.lua').read_text()
    first = resources.pop('stage0')
    words = first + bytes((-len(first)) % 4)
    backend = template.replace('@WORKSPACE@', (source/'workspace.lua').read_text())
    backend = backend.replace('@STAGE_BYTES@', str(len(words))).replace('@STAGE_WORDS@',
        ','.join(str(x[0]) for x in struct.iter_unpack('<I', words)))
    return {'n67_backend.bin': backend.encode(), 'n67-stage1.bin': resources.pop('stage1')}, {
        'stage_bytes':sizes, 'device_status':'not_probed', 'release_status':'internal_test_only',
        'bootstrap_owner':'held Lua TString', 'resident_permissions':'RWX unified image',
        'limitations':['Cache publication not device-tested',
                       'MPU bitmap reservation is not atomic against other firmware loaders'],
        'clang':subprocess.check_output([clang,'--version'],text=True).splitlines()[0]}


if __name__ == "__main__":
    main()
