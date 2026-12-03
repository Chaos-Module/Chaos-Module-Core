#!/usr/bin/env python3
"""ELF32 ARM ET_REL validator and post-processor for NuttX modlib (.ko)."""

import shutil
import struct
import sys
from pathlib import Path

EI_NIDENT = 16
ELFCLASS32 = 1
ELFDATA2LSB = 1
ET_REL = 1
EM_ARM = 40
SHT_SYMTAB = 2
SHN_UNDEF = 0
STT_FILE = 4


def validate_and_postprocess(elf_path: Path, ko_path: Path) -> dict:
    data = elf_path.read_bytes()
    if len(data) < 52 or data[:4] != b"\x7fELF":
        raise ValueError(f"Not a valid ELF file: {elf_path}")

    ei_class, ei_data = data[4], data[5]
    if ei_class != ELFCLASS32 or ei_data != ELFDATA2LSB:
        raise ValueError(f"Expected ELF32 little-endian, got class={ei_class} data={ei_data}")

    e_type, e_machine = struct.unpack_from("<HH", data, 16)
    if e_type != ET_REL:
        raise ValueError(f"Expected ET_REL (1), got e_type={e_type}")
    if e_machine != EM_ARM:
        raise ValueError(f"Expected EM_ARM (40), got e_machine={e_machine}")

    e_shoff, = struct.unpack_from("<I", data, 32)
    e_shentsize, e_shnum, e_shstrndx = struct.unpack_from("<HHH", data, 46)

    sections = []
    for i in range(e_shnum):
        off = e_shoff + i * e_shentsize
        sh_name, sh_type, sh_flags, sh_addr, sh_offset, sh_size, sh_link, sh_info, sh_addralign, sh_entsize = (
            struct.unpack_from("<IIIIIIIIII", data, off)
        )
        sections.append({
            "index": i,
            "name_off": sh_name,
            "type": sh_type,
            "flags": sh_flags,
            "addr": sh_addr,
            "offset": sh_offset,
            "size": sh_size,
            "link": sh_link,
            "entsize": sh_entsize,
        })

    shstr_sec = sections[e_shstrndx]
    shstr_data = data[shstr_sec["offset"]: shstr_sec["offset"] + shstr_sec["size"]]

    def read_str(buf: bytes, offset: int) -> str:
        end = buf.find(b"\x00", offset)
        return buf[offset:end].decode("utf-8", errors="replace") if end != -1 else ""

    has_init_array = False
    undef_symbols = []
    for sec in sections:
        sec["name"] = read_str(shstr_data, sec["name_off"])
        if sec["name"] == ".init_array" and sec["size"] > 0:
            has_init_array = True
        if sec["type"] == SHT_SYMTAB and sec["entsize"] > 0:
            strtab_sec = sections[sec["link"]]
            strtab_data = data[strtab_sec["offset"]: strtab_sec["offset"] + strtab_sec["size"]]
            count = sec["size"] // sec["entsize"]
            for idx in range(1, count):
                soff = sec["offset"] + idx * sec["entsize"]
                st_name, st_value, st_size, st_info, st_other, st_shndx = struct.unpack_from("<IIIBBH", data, soff)
                st_type = st_info & 0xF
                if st_shndx == SHN_UNDEF and st_type != STT_FILE:
                    sym_name = read_str(strtab_data, st_name)
                    if sym_name:
                        undef_symbols.append(sym_name)

    if not has_init_array:
        raise ValueError("Missing non-empty .init_array section required for NuttX insmod")
    if undef_symbols:
        raise ValueError(f"Undefined symbols found in ET_REL: {undef_symbols}")

    ko_path.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(elf_path, ko_path)

    return {
        "elf_class": "ELF32",
        "endianness": "little",
        "machine": "EM_ARM",
        "type": "ET_REL",
        "sections": len(sections),
        "has_init_array": has_init_array,
        "undefined_symbols": len(undef_symbols),
        "size_bytes": ko_path.stat().st_size,
    }


if __name__ == "__main__":
    if len(sys.argv) != 3:
        print(f"Usage: {sys.argv[0]} <input.elf> <output.ko>", file=sys.stderr)
        sys.exit(1)
    report = validate_and_postprocess(Path(sys.argv[1]), Path(sys.argv[2]))
    print(f"OK: {report}")
