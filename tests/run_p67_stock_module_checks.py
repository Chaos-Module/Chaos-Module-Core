#!/usr/bin/env python3
"""Run p67's original module loader with a local AP and simulated OS services."""

import argparse
import hashlib
from inspect import signature
import io
from pathlib import Path
import struct
import sys
import tomllib

from elftools.elf.elffile import ELFFile
from unicorn import Uc, UC_ARCH_ARM, UC_MODE_MCLASS, UC_MODE_THUMB
from unicorn import UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3, UC_ARM_REG_SP, UC_ARM_REG_XPSR


TARGET = "p67-3.101.043"
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from toolchain.elf_postprocess import DESCRIPTOR_ABI
XIP = 0x0C0C0000
RAM = 0x20000000
SCRATCH = 0x21000000
RETURN = SCRATCH + 0x100
API, PUBLISH, READ_IDENTITY = SCRATCH + 0x1200, SCRATCH + 0x1300, SCRATCH + 0x1400
READ_DIRECTORY = SCRATCH + 0x1500
HEAP = 0x30000000
REGISTERS = (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3)


class StockLoader:
    def __init__(self, ap: bytes):
        self.cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
        self.cpu.mem_map(RAM, 0x200000)
        self.cpu.mem_map(SCRATCH, 0x10000)
        self.cpu.mem_map(HEAP, 0x1000000)
        for base in (XIP, 0x2C0C0000):
            self.cpu.mem_map(base, (len(ap) + 4095) & ~4095)
            self.cpu.mem_write(base, ap)
        self.next_allocation = HEAP
        self.allocations = {}
        self.image = b""
        self.position = None
        self.published = {}
        self.services = {
            0x0C1E4180: self.abort,
            0x0C1E45BC: lambda: SCRATCH + 0x200,
            0x0C1E6A80: lambda: 0,
            0x0C1E6BA0: lambda: 0,
            0x0C1D0A98: self.open,
            0x0C1CFF2C: self.stat,
            0x0C1D0524: self.seek,
            0x0C1D129C: self.read,
            0x0C1B9E48: self.close,
            0x0C588980: self.fill,
            0x0C588538: self.search,
            0x0C1F0AB8: self.copy_name,
            0x0C1F06B4: self.duplicate_name,
            0x0C1F0C48: self.compare_names,
            0x0C1F903C: lambda size: self.alloc(size),
            0x0C1F9064: lambda align, size: self.alloc(size, align),
            0x0C1F9090: self.resize,
            0x0C1F90BC: lambda size: self.alloc(size),
            0x0C1F8FF8: self.free,
            PUBLISH: self.publish,
            READ_IDENTITY: self.read_identity,
            READ_DIRECTORY: self.read_directory,
        }
        for address in self.services:
            self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=address, end=address)
        self.cpu.mem_write(API, struct.pack("<5I", 20, DESCRIPTOR_ABI,
                                          READ_IDENTITY | 1, PUBLISH | 1, READ_DIRECTORY | 1))

    def run_service(self, cpu, address, _size, _data):
        handler = self.services[address]
        number = len(signature(handler).parameters)
        args = [cpu.reg_read(reg) for reg in REGISTERS[:number]]
        cpu.reg_write(UC_ARM_REG_R0, handler(*args) & 0xFFFFFFFF)
        cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))

    def call(self, function, *args):
        for reg, value in zip(REGISTERS, (*args, 0, 0, 0, 0)):
            self.cpu.reg_write(reg, value)
        self.cpu.reg_write(UC_ARM_REG_SP, SCRATCH + 0xF000)
        self.cpu.reg_write(UC_ARM_REG_LR, RETURN | 1)
        self.cpu.reg_write(UC_ARM_REG_XPSR, 0x1000000)
        # The stock loader relocates every section of the enlarged Core.
        # Keep a finite, separate budget for loading, leaving UI calls unchanged.
        # With a 651,880-byte image the loader is still relocating at 6M
        # instructions and returns by 6.1M. Bound work by image size and a cap.
        if function == 0x0C203A50:
            limit = max(6_000_000, min(9_000_000, len(self.image) * 11))
        else:
            limit = getattr(self, "callback_budgets", {}).get(function, 3_000_000)
        self.cpu.emu_start(function | 1, RETURN, count=limit)
        assert self.cpu.reg_read(UC_ARM_REG_PC) == RETURN, "firmware function did not return"
        return self.cpu.reg_read(UC_ARM_REG_R0)

    def name(self, pointer, limit=128):
        return bytes(self.cpu.mem_read(pointer, limit)).split(b"\0", 1)[0]

    def abort(self, location, line):
        raise AssertionError(f"firmware loader assertion: {self.name(location)!r}, line {line}")

    def alloc(self, size, alignment=16):
        start = (self.next_allocation + alignment - 1) & -alignment
        self.next_allocation = start + max(size, 4)
        assert self.next_allocation < HEAP + 0x1000000
        self.allocations[start] = size
        return start

    def resize(self, pointer, size):
        replacement = self.alloc(size)
        if pointer:
            data = self.cpu.mem_read(pointer, min(size, self.allocations[pointer]))
            self.cpu.mem_write(replacement, bytes(data))
            self.free(pointer)
        return replacement

    def free(self, pointer):
        if pointer:
            self.allocations.pop(pointer)
        return 0

    def open(self, path, flags):
        assert self.name(path) == b"/p2/module.ko" and flags == 1 and self.position is None
        self.position = 0
        return 3

    def close(self, fd):
        assert fd == 3 and self.position is not None
        self.position = None
        return 0

    def stat(self, fd, out):
        assert fd == 3
        self.cpu.mem_write(out, bytes(0x60))
        self.cpu.mem_write(out + 0x20, struct.pack("<Q", len(self.image)))
        return 0

    def seek(self, fd, _padding, offset, high):
        assert fd == 3 and high == 0 and offset <= len(self.image)
        self.position = offset
        self.cpu.reg_write(UC_ARM_REG_R1, 0)
        return offset

    def read(self, fd, out, size):
        assert fd == 3 and self.position is not None
        data = self.image[self.position:self.position + size]
        self.cpu.mem_write(out, data)
        self.position += len(data)
        return len(data)

    def fill(self, out, byte, count):
        self.cpu.mem_write(out, bytes([byte & 255]) * count)
        return out

    def search(self, source, byte, count):
        offset = self.cpu.mem_read(source, count).find(byte & 255)
        return source + offset if offset >= 0 else 0

    def duplicate_name(self, source):
        name = self.name(source) + b"\0"
        output = self.alloc(len(name))
        self.cpu.mem_write(output, name)
        return output

    def copy_name(self, output, source, count):
        self.cpu.mem_write(output, self.name(source, count).ljust(count, b"\0"))
        return output

    def compare_names(self, first, second, count):
        left, right = self.name(first, count), self.name(second, count)
        return (left > right) - (left < right)

    def publish(self, owner, pointer, length):
        assert owner != 0 and 0 < length <= 192
        self.published[owner] = bytes(self.cpu.mem_read(pointer, length)).decode("utf-8")
        return 0

    def read_identity(self, owner, field, output, capacity):
        assert owner != 0
        value = {1: b"Xiaomi Smart Band 10 Pro", 2: b"3.101.043"}.get(field)
        if not value or len(value) > capacity:
            return -19
        self.cpu.mem_write(output, value)
        return len(value)

    def read_directory(self, owner, offset, output, capacity):
        assert owner != 0 and 0 < capacity <= 8
        rows = [(1, b"photos"), (2, b"notes.txt")][offset:offset + capacity]
        for index, entry in enumerate(rows):
            self.cpu.mem_write(output + 98 * index, struct.pack("<B97s", *entry))
        return len(rows)

    def load(self, image, identifier):
        self.image = image
        self.cpu.mem_write(SCRATCH + 0x1000, b"/p2/module.ko\0")
        self.cpu.mem_write(SCRATCH + 0x1100, identifier + b"\0")
        handle = self.call(0x0C203A50, SCRATCH + 0x1000, SCRATCH + 0x1100)
        assert self.position is None
        return handle


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    parser.add_argument("modules", type=Path)
    parser.add_argument("--extra", type=Path, action="append", default=[], help="also load a third-party module ELF")
    args = parser.parse_args()
    profile = tomllib.loads((ROOT / "firmwares" / TARGET / "profile.toml").read_text(encoding="utf-8"))
    ap = args.ap.read_bytes()
    assert hashlib.sha256(ap).hexdigest() == profile["ap_sha256"], "AP does not match p67-3.101.043"
    loader = StockLoader(ap)
    prior = {}
    paths = [args.modules / name / f"{name}.elf" for name in ("file_management",)]
    for owner, path in enumerate([*paths, *args.extra], 1):
        name = path.stem
        image = path.read_bytes()
        elf = ELFFile(io.BytesIO(image))
        handle = loader.load(image, name.encode("ascii"))
        assert handle in loader.allocations, (name, handle, bytes(loader.cpu.mem_read(SCRATCH + 0x200, 4)))
        address, _, _, code_size, data_size = struct.unpack("<5I", loader.cpu.mem_read(handle + 0x74, 20))
        assert code_size >= elf.get_section_by_name(".text")["sh_size"]
        assert address in loader.allocations
        descriptor = bytes(loader.cpu.mem_read(address, 48))
        size, abi, identifier, activate, deactivate = struct.unpack("<II32sII", descriptor)
        assert (size, abi, identifier.rstrip(b"\0")) == (48, DESCRIPTOR_ABI, name.encode("ascii"))
        assert all(address + size <= callback < address + code_size and callback & 1
                   for callback in (activate, deactivate))
        assert loader.call(activate, API, owner) == 0
        expected = {"file_management": "/data\nphotos/\nnotes.txt"}
        message = loader.published.pop(owner)
        assert message and message == expected.get(name, message)
        assert loader.call(deactivate) == 0
        assert loader.call(activate, API, owner) == 0 and loader.published[owner] == message
        assert loader.load(image, name.encode("ascii")) == 0, "native loader accepted duplicate"
        for other_address, other_data in prior.items():
            assert bytes(loader.cpu.mem_read(other_address, len(other_data))) == other_data
        prior[address] = descriptor
        print(f"{name}: native loader returned verified descriptor, code={code_size} data={data_size}")


if __name__ == "__main__":
    main()
