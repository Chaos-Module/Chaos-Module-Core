# SPDX-License-Identifier: Apache-2.0
"""Resolve fixed intra-section Thumb branches of the P67 Core at build time.

The input is the validated, fully combined Core object, never a Cube or a
firmware image. Its .text is a single immutable allocation. The exact same
relative branches work at any base. LLD supplies the instruction bytes. We
decode each result independently and leave every address-dependent record
to the stock loader.
"""
from io import BytesIO
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile

from elftools.elf.elffile import ELFFile

CALL, JUMP = 10, 30
PLACEHOLDER = {CALL: b"\xff\xf7\xfe\xff", JUMP: b"\xff\xf7\xfe\xbf"}


def branch_destination(code: bytes, offset: int, kind: int) -> int:
    """Decode the destination of BL T1 or unconditional B.W T4 in .text."""
    hi, lo = struct.unpack("<HH", code)
    if hi & 0xF800 != 0xF000 or lo & 0xD000 != {CALL: 0xD000, JUMP: 0x9000}[kind]:
        raise ValueError("Unexpected Thumb branch after linking")
    sign = hi >> 10 & 1
    i1 = 1 ^ sign ^ (lo >> 13 & 1)
    i2 = 1 ^ sign ^ (lo >> 11 & 1)
    delta = (i1 << 23) | (i2 << 22) | ((hi & 1023) << 12) | ((lo & 2047) << 1)
    return offset + 4 + delta - (sign << 24)


def resolve(source: bytes, linked_text: bytes) -> tuple[bytes, int]:
    doc = ELFFile(BytesIO(source))
    text_id = doc.get_section_index(".text")
    rel_id = doc.get_section_index(".rel.text")
    if (doc.elfclass != 32 or not doc.little_endian or doc["e_machine"] != "EM_ARM"
            or doc["e_type"] != "ET_REL" or doc["e_phnum"] or doc["e_shentsize"] != 40
            or text_id is None or rel_id is None):
        raise ValueError("Unexpected Core layout")
    text = doc.get_section(text_id)
    table = doc.get_section(rel_id)
    if (text["sh_addr"] or text["sh_size"] != len(linked_text)
            or table["sh_type"] != "SHT_REL" or table["sh_info"] != text_id
            or table["sh_entsize"] != 8 or table["sh_size"] % 8):
        raise ValueError("Core text layout changed during linking")
    symbols = doc.get_section(table["sh_link"])
    original = text.data()
    updated = bytearray(source)
    start = table["sh_offset"]
    end = start + table["sh_size"]
    retained = bytearray()
    positions = []
    for i, record in enumerate(table.iter_relocations()):
        pos, kind = record["r_offset"], record["r_info_type"]
        positions.append(pos)
        if pos + 4 > len(original):
            raise ValueError("Invalid .text relocation")
        if kind in PLACEHOLDER and original[pos:pos + 4] == PLACEHOLDER[kind]:
            symbol = symbols.get_symbol(record["r_info_sym"])
            addr = symbol["st_value"]
            if (symbol["st_shndx"] == text_id and symbol["st_info"]["type"] == "STT_FUNC"
                    and addr & 1 and addr < len(original) and pos % 2 == 0):
                encoded = linked_text[pos:pos + 4]
                if branch_destination(encoded, pos, kind) != addr - 1:
                    raise ValueError("Resolved Thumb branch misses its original target")
                at = text["sh_offset"] + pos
                updated[at:at + 4] = encoded
                continue
        retained.extend(source[start + i * 8:start + i * 8 + 8])
    positions.sort()
    if any(b - a < 4 for a, b in zip(positions, positions[1:])):
        raise ValueError("Overlapping Core relocations")
    removed = table["sh_size"] - len(retained)
    headers = doc["e_shoff"]
    if (headers < end or end > len(source) or not retained
            or start < text["sh_offset"] + text["sh_size"]):
        raise ValueError("Unexpected Core relocation layout")
    # Only file offsets change. Section indices, symbols, addresses, alignment,
    # init array and all remaining relocations stay in the original order.
    for i, section in enumerate(doc.iter_sections()):
        entry = headers + i * 40
        offset = section["sh_offset"]
        if i == rel_id:
            struct.pack_into("<I", updated, entry + 20, len(retained))
        elif offset >= end:
            if removed % max(1, section["sh_addralign"]):
                raise ValueError("Core section alignment changed")
            struct.pack_into("<I", updated, entry + 16, offset - removed)
        elif section["sh_type"] != "SHT_NOBITS" and offset + section["sh_size"] > start:
            raise ValueError("Overlapping Core sections")
    struct.pack_into("<I", updated, 32, headers - removed)
    updated[start:end] = retained
    return bytes(updated), removed // 8


def resolve_core(elf: Path, ko: Path, linker: str) -> dict:
    from toolchain.elf_postprocess import validate_artifact

    # The recursive compiler-helper check needs the original call graph.
    original = validate_artifact(elf)
    with tempfile.TemporaryDirectory(prefix="chaos-core-link-") as directory:
        linked = Path(directory) / "linked.elf"
        subprocess.run([linker, "-Ttext=0x10000", "--entry=chaos_core_init",
                        str(elf), "-o", str(linked)], check=True)
        with linked.open("rb") as stream:
            text = ELFFile(stream).get_section_by_name(".text").data()
        body, count = resolve(elf.read_bytes(), text)
        checked = Path(directory) / "core.ko"
        checked.write_bytes(body)
        # Keep the unstripped .elf for diagnostics. LLVM preserves externally
        # visible symbols and those referenced by the remaining relocations.
        objcopy = shutil.which("llvm-objcopy")
        if not objcopy:
            sibling = Path(linker).with_name("llvm-objcopy" + Path(linker).suffix)
            objcopy = str(sibling) if sibling.is_file() else None
        if objcopy:
            stripped = Path(directory) / "stripped.ko"
            subprocess.run([objcopy, "--strip-unneeded", str(checked), str(stripped)], check=True)
            candidate = stripped.read_bytes()
            before = ELFFile(BytesIO(body))
            after = ELFFile(BytesIO(candidate))
            for section in before.iter_sections():
                if not section["sh_flags"] & 2:  # SHF_ALLOC
                    continue
                other = after.get_section_by_name(section.name)
                if (other is None or any(section[k] != other[k] for k in
                        ("sh_size", "sh_type", "sh_flags", "sh_addralign"))
                        or (section["sh_type"] != "SHT_NOBITS" and section.data() != other.data())):
                    raise ValueError("Stripping changed a loaded Core section")
            checked, body = stripped, candidate
        report = validate_artifact(checked)
        report["stripped_unused_symbols"] = bool(objcopy)
        if report["memory_helpers_checked"] != original["memory_helpers_checked"]:
            raise ValueError("Core helper set changed")
        report["prelinked_branches"] = count
        ko.write_bytes(body)
        return report
