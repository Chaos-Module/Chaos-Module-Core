#!/usr/bin/env python3
"""Execute the built ARM memory helpers, rather than x86 host substitutes.

Optional audit dependencies: pyelftools==0.32, unicorn==2.1.4.
Run after the ARM build: python3 tests/run_arm_memory_checks.py <chaos_core.elf>
Use --expect-recursion only to reproduce the original broken artifact.
"""
import argparse
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from toolchain.thumb_relocation import relocate_mov

from elftools.elf.elffile import ELFFile
from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS
from unicorn.arm_const import UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3
from unicorn.arm_const import UC_ARM_REG_SP, UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_XPSR

RAM, STOP = 0x20000000, 0x100FF000


def load_module(path, *, cpu=None, code_base=0x10000000):
    if cpu is None:
        cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
        cpu.mem_map(RAM, 0x20000)
    with open(path, "rb") as file:
        elf = ELFFile(file)
        bases = {}
        # A full Core has more than 64 KiB of text and over 1 MiB of BSS.
        # Never overwrite instructions with a later section or the return trap.
        cursor = code_base
        for index, section in enumerate(elf.iter_sections()):
            if section["sh_flags"] & 2:
                span = max(4096, (section["sh_size"] + 4095) & ~4095)
                if cursor <= STOP < cursor + span:
                    cursor = STOP + 4096
                bases[index] = cursor
                cpu.mem_map(cursor, span)
                cursor += span
                if section["sh_type"] != "SHT_NOBITS" and section["sh_size"]:
                    cpu.mem_write(bases[index], section.data())
        cpu.mem_map(STOP, 4096)
        symbols = elf.get_section_by_name(".symtab")

        def address(symbol):
            index = symbol["st_shndx"]
            return bases[index] + symbol["st_value"] if isinstance(index, int) else symbol["st_value"]

        entries = {s.name: address(s) for s in symbols.iter_symbols()
                   if s["st_info"]["type"] in {"STT_FUNC", "STT_OBJECT"} and isinstance(s["st_shndx"], int)}
        for section in elf.iter_sections():
            if section["sh_type"] != "SHT_REL" or section["sh_info"] not in bases:
                continue
            for relocation in section.iter_relocations():
                place = bases[section["sh_info"]] + relocation["r_offset"]
                target = address(symbols.get_symbol(relocation["r_info_sym"]))
                kind = relocation["r_info_type"]
                if kind in (10, 30):
                    h1, h2 = struct.unpack("<HH", cpu.mem_read(place, 4))
                    sign = (h1 >> 10) & 1
                    i1, i2 = 1 ^ ((h2 >> 13) & 1) ^ sign, 1 ^ ((h2 >> 11) & 1) ^ sign
                    addend = (sign << 24) | (i1 << 23) | (i2 << 22) | ((h1 & 1023) << 12) | ((h2 & 2047) << 1)
                    if sign:
                        addend -= 1 << 25
                    delta = (target & ~1) + addend - place
                    sign, i1, i2 = (delta >> 24) & 1, (delta >> 23) & 1, (delta >> 22) & 1
                    h1 = (h1 & 0xF800) | sign << 10 | (delta >> 12) & 1023
                    h2 = (h2 & 0xD000) | (1 ^ i1 ^ sign) << 13 | (1 ^ i2 ^ sign) << 11 | (delta >> 1) & 2047
                    cpu.mem_write(place, struct.pack("<HH", h1, h2))
                elif kind in (2, 3):
                    addend, = struct.unpack("<I", cpu.mem_read(place, 4))
                    value = target + addend - (place if kind == 3 else 0)
                    cpu.mem_write(place, struct.pack("<I", value & 0xFFFFFFFF))
                elif kind in (47, 48):
                    symbol = symbols.get_symbol(relocation["r_info_sym"])
                    instruction = struct.unpack("<HH", cpu.mem_read(place, 4))
                    thumb = symbol["st_info"]["type"] == "STT_FUNC" and bool(target & 1)
                    cpu.mem_write(place, struct.pack("<HH", *relocate_mov(*instruction, target, kind, thumb)))
                else:
                    raise ValueError(f"Unsupported audit relocation: {kind}")
    return cpu, entries


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf")
    parser.add_argument("--expect-recursion", action="store_true")
    args = parser.parse_args()
    cpu, functions = load_module(args.elf)

    def call(name, *values):
        for register, value in zip((UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3),
                                   (*values, 0, 0, 0, 0)):
            cpu.reg_write(register, value)
        cpu.reg_write(UC_ARM_REG_SP, RAM + 0x1F000)
        cpu.reg_write(UC_ARM_REG_LR, STOP | 1)
        cpu.reg_write(UC_ARM_REG_XPSR, 0x1000000)
        cpu.emu_start(functions[name] | 1, STOP, count=50000)
        assert cpu.reg_read(UC_ARM_REG_PC) == STOP, f"{name} did not return within the instruction budget"
        return cpu.reg_read(UC_ARM_REG_R0)

    if args.expect_recursion:
        try:
            call("__aeabi_memcpy", RAM + 4096, RAM + 8192, 40)
        except AssertionError as error:
            print("Reproduced original ARM non-return:", error)
            return
        raise AssertionError("original helper unexpectedly returned")

    checks = 0
    if "__aeabi_llsr" in functions or "__aeabi_llsl" in functions:
        for v in (0, 1, 1 << 63, 0x807F10115FAB0403, 2**64 - 1):
            for n in range(65):
                for name, expected in (("__aeabi_llsr", v >> n), ("__aeabi_llsl", (v << n) % 2**64)):
                    lo = call(name, v & 0xffffffff, v >> 32, n)
                    assert lo | (cpu.reg_read(UC_ARM_REG_R1) << 32) == expected, (name, v, n)
                    checks += 1
    source, dest = RAM + 4096, RAM + 8192
    pattern = bytes(range(256)) * 5
    for length in (0, 1, 40, 255, 1024):
        for name in ("memcpy", "__aeabi_memcpy", "__aeabi_memcpy4", "__aeabi_memcpy8"):
            cpu.mem_write(source, pattern)
            cpu.mem_write(dest, b"\xEE" * 1040)
            result = call(name, dest, source, length)
            assert bytes(cpu.mem_read(dest, length)) == pattern[:length], name
            assert bytes(cpu.mem_read(dest + length, 1)) == b"\xEE", name
            if name == "memcpy":
                assert result == dest
            checks += 1
        for name in ("memmove", "__aeabi_memmove", "__aeabi_memmove4"):
            for start, end in ((0, 7), (7, 0)):
                cpu.mem_write(source, pattern)
                expected = bytearray(pattern)
                expected[end:end + length] = pattern[start:start + length]
                call(name, source + end, source + start, length)
                assert bytes(cpu.mem_read(source, len(pattern))) == expected, name
                checks += 1
        for name in ("__aeabi_memclr", "__aeabi_memclr4", "__aeabi_memclr8"):
            cpu.mem_write(dest, b"\xAA" * 1040)
            call(name, dest, length)
            assert bytes(cpu.mem_read(dest, length + 1)) == b"\0" * length + b"\xAA", name
            checks += 1
        for name in ("memset", "__aeabi_memset", "__aeabi_memset4"):
            call(name, dest, 0x1AB, length) if name == "memset" else call(name, dest, length, 0x1AB)
            assert bytes(cpu.mem_read(dest, length)) == b"\xAB" * length, name
            checks += 1
    print(f"ARM memory checks passed: {checks}; copy, overlap, zero length, fill, clear, canaries")


if __name__ == "__main__":
    main()
