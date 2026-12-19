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
SHT_REL = 9
SHN_UNDEF = 0
STT_FUNC = 2
STT_FILE = 4
DESCRIPTOR_ABI = 2


def _check_memory_helper_calls(data: bytes, sections: list[dict]) -> int:
    """Reject recursive compiler runtime helpers, including function aliases.

    A no_std module can have zero undefined symbols yet loop forever when LLVM
    lowers an AEABI wrapper's call to memcpy back into that same wrapper.
    Inspect relocations rather than source names or unresolved branch bytes.
    """
    functions: dict[tuple[int, int], dict] = {}
    symbol_nodes: dict[int, dict[int, tuple[int, int]]] = {}
    for table in sections:
        if table["type"] != SHT_SYMTAB or not table["entsize"]:
            continue
        strings = sections[table["link"]]
        names = data[strings["offset"]:strings["offset"] + strings["size"]]
        nodes = {}
        for index in range(1, table["size"] // table["entsize"]):
            offset = table["offset"] + index * table["entsize"]
            name, value, size, info, _, section = struct.unpack_from("<IIIBBH", data, offset)
            if info & 15 != STT_FUNC or not 0 < section < len(sections) or not size:
                continue
            end = names.find(b"\0", name)
            label = names[name:end].decode("utf-8", "replace")
            node = (section, value & ~1)  # aliases share a Thumb entry point
            function = functions.setdefault(node, {"size": size, "names": set()})
            function["size"] = max(function["size"], size)
            function["names"].add(label)
            nodes[index] = node
        symbol_nodes[table["index"]] = nodes

    graph: dict[tuple[int, int], set] = {}
    for table in sections:
        if table["type"] != SHT_REL:
            continue
        symbols = symbol_nodes.get(table["link"], {})
        for index in range(table["size"] // (table["entsize"] or 8)):
            offset, info = struct.unpack_from("<II", data, table["offset"] + index * (table["entsize"] or 8))
            if info & 255 not in (10, 28, 29, 30):  # ARM/Thumb call or tail call
                continue
            target = symbols.get(info >> 8)
            if target is None:
                continue
            for node, function in functions.items():
                if node[0] == table["info"] and node[1] <= offset < node[1] + function["size"]:
                    graph.setdefault(node, set()).add(target)

    roots = [node for node, f in functions.items() if any(
        n in {"memcpy", "memmove", "memset", "memcmp", "bcmp"} or n.startswith("__aeabi_mem")
        for n in f["names"])]
    path, active, done = [], set(), set()

    def visit(node):
        if node in active:
            cycle = path[path.index(node):] + [node]
            labels = ["/".join(sorted(functions[n]["names"])) for n in cycle]
            raise ValueError("Recursive memory helper call: " + " -> ".join(labels))
        if node in done:
            return
        active.add(node)
        path.append(node)
        for target in graph.get(node, ()):
            visit(target)
        path.pop()
        active.remove(node)
        done.add(node)

    for root in roots:
        visit(root)
    return len(roots)


def validate_explicit_entry(data: bytes, entry_symbol: str) -> None:
    """Validate the ET_REL contract shared by the .031 Core and Cube adapters."""
    from elftools.elf.elffile import ELFFile
    import io

    elf = ELFFile(io.BytesIO(data))
    symbols = elf.get_section_by_name(".symtab")
    entries = symbols.get_symbol_by_name(entry_symbol) if symbols else None
    if (not entries or len(entries) != 1 or
            any((sec.name == ".init_array" or sec["sh_type"] == "SHT_INIT_ARRAY")
                and sec["sh_size"] for sec in elf.iter_sections())):
        raise ValueError("Expected one explicit ET_REL entry and no constructors")
    fn = entries[0]
    entry = elf["e_entry"]
    text = elf.get_section_by_name(".text")
    if (fn["st_info"]["type"] != "STT_FUNC" or fn["st_info"]["bind"] != "STB_GLOBAL"
            or fn["st_shndx"] != 1 or not text or elf.get_section(1).name != ".text"
            or text["sh_flags"] & 7 != 6 or not entry & 1 or entry != fn["st_value"]
            or not fn["st_size"] or (entry & ~1) + fn["st_size"] > text["sh_size"]):
        raise ValueError("Invalid ET_REL Thumb entry in executable .text")
    for section in elf.iter_sections():
        if section["sh_type"] == "SHT_RELA":
            raise ValueError("Explicit-entry loader requires REL relocations")
        if section["sh_type"] == "SHT_REL":
            target = elf.get_section(section["sh_info"])
            for item in section.iter_relocations():
                if item["r_info_type"] in (47, 48):  # THM_MOVW_ABS_NC / THM_MOVT_ABS
                    at = item["r_offset"]
                    operand = elf.get_section(section["sh_link"]).get_symbol(item["r_info_sym"])
                    if (section["sh_info"] != 1 or at & 1 or at + 4 > text["sh_size"]
                            or not isinstance(operand["st_shndx"], int)
                            or not elf.get_section(operand["st_shndx"])["sh_flags"] & 2):
                        raise ValueError("Invalid Thumb address relocation")
                    first, second = struct.unpack_from("<HH", text.data(), at)
                    opcode = 0xf240 if item["r_info_type"] == 47 else 0xf2c0
                    if first & 0xfbf0 != opcode or second & 0x8000:
                        raise ValueError("Unexpected instruction for Thumb address relocation")
                    continue
                if item["r_info_type"] == 30:  # R_ARM_THM_JUMP24
                    callee = elf.get_section(section["sh_link"]).get_symbol(item["r_info_sym"])
                    at = item["r_offset"]
                    if (section["sh_info"] != 1 or callee["st_shndx"] != 1
                            or callee["st_info"]["type"] != "STT_FUNC"
                            or not callee["st_value"] & 1 or at & 1
                            or callee["st_value"] >= text["sh_size"]
                            or abs((callee["st_value"] & ~1) - at - 4) >= 1 << 24
                            or text.data()[at:at+4] != bytes.fromhex("fff7febf")):
                        raise ValueError("Invalid explicit-entry Thumb tail branch")
                    continue
                if (item["r_info_type"] not in (2, 10)
                        or item["r_offset"] + 4 > target["sh_size"]):
                    raise ValueError("Unverified explicit-entry relocation")


def validate_artifact(elf_path: Path, *, descriptor_id: str | None = None,
                      entry_symbol: str | None = None) -> dict:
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
            "info": sh_info,
            "entsize": sh_entsize,
        })

    shstr_sec = sections[e_shstrndx]
    shstr_data = data[shstr_sec["offset"]: shstr_sec["offset"] + shstr_sec["size"]]

    def read_str(buf: bytes, offset: int) -> str:
        end = buf.find(b"\x00", offset)
        return buf[offset:end].decode("utf-8", errors="replace") if end != -1 else ""

    has_init_array = False
    undef_symbols = []
    descriptors = []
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
                sym_name = read_str(strtab_data, st_name)
                if st_shndx == SHN_UNDEF and st_type != STT_FILE:
                    if sym_name:
                        undef_symbols.append(sym_name)
                if sym_name == "CHAOS_MODULE_DESCRIPTOR":
                    descriptors.append((st_shndx, st_value, st_size, st_info))

    if entry_symbol is not None:
        if descriptor_id is not None:
            raise ValueError("An explicit entry cannot also be a descriptor-only image")
        validate_explicit_entry(data, entry_symbol)
    if entry_symbol is None and descriptor_id is None and not has_init_array:
        raise ValueError("Missing non-empty .init_array section required for NuttX insmod")
    if descriptor_id is not None:
        if has_init_array or len(descriptors) != 1:
            raise ValueError("Business image must contain one descriptor and no constructor")
        section_index, value, size, kind = descriptors[0]
        if not 0 < section_index < len(sections) or size != 48 or kind != 0x11 or value != 0:
            raise ValueError("Invalid ARM module descriptor symbol")
        section = sections[section_index]
        start = section["offset"] + value
        if section["name"] != ".text" or size > section["size"] or section["flags"] & 0x7 != 0x6:
            raise ValueError("Module descriptor must begin the executable read-only allocation")
        if (struct.unpack_from("<II", data, start) != (48, DESCRIPTOR_ABI)
                or data[start+8:start+40] != descriptor_id.encode("ascii").ljust(32, b"\0")):
            raise ValueError("Module descriptor ABI or ID differs from the manifest")
        callbacks = set()
        for rel in sections:
            if rel["type"] != SHT_REL or rel["info"] != section_index:
                continue
            for offset in range(rel["offset"], rel["offset"] + rel["size"], 8):
                place, info = struct.unpack_from("<II", data, offset)
                if place in (value + 40, value + 44) and info & 255 == 2:  # R_ARM_ABS32
                    symbols = sections[rel["link"]]
                    entry = symbols["offset"] + (info >> 8) * symbols["entsize"]
                    _, fn_value, _, fn_kind, _, fn_section = struct.unpack_from("<IIIBBH", data, entry)
                    if (fn_kind & 15 == STT_FUNC and 0 < fn_section < len(sections)
                            and sections[fn_section]["name"] == ".text" and fn_value & 1
                            and size <= fn_value < sections[fn_section]["size"]
                            and data[start+place:start+place+4] == b"\0" * 4):
                        callbacks.add(place)
        if callbacks != {value + 40, value + 44}:
            raise ValueError("Module descriptor callbacks must relocate to functions in .text")
    if undef_symbols:
        raise ValueError(f"Undefined symbols found in ET_REL: {undef_symbols}")

    memory_helpers = _check_memory_helper_calls(data, sections)

    return {
        "elf_class": "ELF32",
        "endianness": "little",
        "machine": "EM_ARM",
        "type": "ET_REL",
        "sections": len(sections),
        "has_init_array": has_init_array,
        "undefined_symbols": len(undef_symbols),
        "memory_helpers_checked": memory_helpers,
        "size_bytes": len(data),
    }


def validate_and_postprocess(elf_path: Path, ko_path: Path, *, entry_symbol: str | None = None) -> dict:
    report = validate_artifact(elf_path, entry_symbol=entry_symbol)
    ko_path.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(elf_path, ko_path)
    return report


if __name__ == "__main__":
    if len(sys.argv) != 3:
        print(f"Usage: {sys.argv[0]} <input.elf> <output.ko>", file=sys.stderr)
        sys.exit(1)
    report = validate_and_postprocess(Path(sys.argv[1]), Path(sys.argv[2]))
    print(f"OK: {report}")
