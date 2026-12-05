#!/usr/bin/env python3
"""Run the N67 materializer and FileManagement Cube on ARM with modeled UI callbacks."""

import argparse
from hashlib import sha256
from io import BytesIO
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import tomllib
from zipfile import ZipFile

from elftools.elf.elffile import ELFFile
from run_n67_core_checks import Machine, ROOT
from toolchain.cube_package import read_verified_package
from toolchain.n67_loader import EntryKind, build_bundle, validate_cube_bundle
from unicorn.arm_const import UC_ARM_REG_SP


RELOCATOR = 0x3C100000
INPUT = 0x3C110000
OUTPUT = 0x3C140000
DESCRIPTOR = 0x20002400
HOST = 0x20002500
UI = 0x20002600
TRAPS = 0x20002700
OWNER = 37
PARENT = 0x3C400000
SAMPLE = b"N67 Cube text preview\n"


def build_relocator(directory):
    compiler = shutil.which("clang")
    if not compiler:
        raise RuntimeError("clang is required for the N67 ARM loader check")
    output = directory / "materializer.elf"
    source = ROOT / "loader/n67"
    subprocess.run([compiler, "--target=thumbv8m.main-none-eabi", "-mcpu=cortex-m33", "-mthumb",
                    "-mfloat-abi=soft", "-Oz", "-fropi", "-ffreestanding", "-fno-builtin",
                    "-fno-stack-protector", "-ffunction-sections", "-fdata-sections", "-nostdlib",
                    "-fuse-ld=lld", "-Wl,--gc-sections", "-Wl,-T," + str(source / "stage.ld"),
                    "-Wl,-e,chaos_n67_materialize_cube", str(source / "bundle.c"), "-o", str(output)], check=True)
    with output.open("rb") as stream:
        elf = ELFFile(stream)
        section = elf.get_section_by_name(".text")
        entry = elf.header["e_entry"]
        assert section["sh_addr"] == 0 and entry & 1 and entry < section["sh_size"]
        return entry, section.data()


class CubeMachine(Machine):
    def __init__(self, ap):
        self.callbacks = {}
        self.rows = []
        self.pages_requested = []
        self.reads = []
        super().__init__(ap)
        functions = (self.open_page, self.redraw, self.row, self.directory, self.preview)
        addresses = tuple(TRAPS + 4 * index for index in range(len(functions)))
        self.callbacks = dict(zip(addresses, functions))
        open_page, redraw, row, directory, preview = (address | 1 for address in addresses)
        self.cpu.mem_write(HOST, struct.pack("<5I", 20, 1, OWNER, open_page, redraw))
        self.cpu.mem_write(UI, struct.pack("<7I", 28, 1, OWNER, PARENT, row, directory, preview))

    def hook(self, uc, address, size, data):
        callback = self.callbacks.get(address)
        if callback is None:
            return super().hook(uc, address, size, data)
        self.ret(callback(*self.args()))

    def open_page(self, owner, page, *_):
        assert owner == OWNER and page in (1, 2)
        self.pages_requested.append(page)
        return 0

    def redraw(self, owner, *_):
        assert owner == OWNER
        return 0

    def row(self, parent, title, value, action):
        assert parent == PARENT
        self.rows.append((self.string(title), self.string(value), action))
        return 1

    def directory(self, owner, path, length, offset):
        assert owner == OWNER and offset == 0
        relative = bytes(self.cpu.mem_read(path, length)) if length else b""
        rows, limit = self.words(self.cpu.reg_read(UC_ARM_REG_SP), 2)
        assert limit == 9
        entries = {b"": (1, b"photos"), b"photos": (2, b"note.txt")}
        kind, name = entries[relative]
        self.reads.append(relative)
        self.cpu.mem_write(rows, struct.pack("<B97s", kind, name))
        return 1

    def preview(self, owner, path, length, output):
        assert owner == OWNER and bytes(self.cpu.mem_read(path, length)) == b"photos/note.txt"
        limit, = self.words(self.cpu.reg_read(UC_ARM_REG_SP))
        assert limit == 2049
        self.cpu.mem_write(output, SAMPLE)
        return len(SAMPLE)

    def action(self, title):
        action, = (action for text, _, action in self.rows if text == title)
        self.rows.clear()
        return action


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    parser.add_argument("package", type=Path)
    args = parser.parse_args()
    profile = tomllib.loads((ROOT / "firmwares/n67-3.1.190/profile.toml").read_text(encoding="utf-8"))
    ap = args.ap.read_bytes()
    assert sha256(ap).hexdigest() == profile["ap_sha256"]
    verify_resource_abi(ap)
    report, contents = read_verified_package(args.package, profile)
    assert report["id"] == "file_management"
    with ZipFile(BytesIO(contents)) as archive:
        bundle, _ = build_bundle(archive.read("module.ko"), "cube_plugin", entry_kind=EntryKind.CUBE_MODULE)
    plan = validate_cube_bundle(bundle, report["id"])
    assert plan == report["native_load_plan"]
    with tempfile.TemporaryDirectory(prefix="chaos-n67-cube-") as path:
        entry, relocator = build_relocator(Path(path))

    for base in (OUTPUT, 0x3D220000):
        machine = CubeMachine(ap)
        machine.cpu.mem_write(RELOCATOR, relocator)
        machine.cpu.mem_write(INPUT, bundle)
        machine.cpu.mem_write(0x2015E000, struct.pack("<2I", base, DESCRIPTOR))
        assert machine.call(RELOCATOR + entry, INPUT, len(bundle), base, plan["image_bytes"]) == 0
        pointer, = machine.words(DESCRIPTOR)
        assert pointer == base + plan["entry_offset"]
        size, magic, abi, identifier, pages, activate, deactivate, title, render, event = machine.words(pointer, 10)
        assert (size, magic, abi, pages) == (40, 0x31414243, 1, 0x80000003)
        assert machine.string(identifier) == "file_management"

        assert machine.call(activate, HOST) == 0
        assert machine.string(machine.call(title, 0)) == "文件管理"
        assert machine.call(render, 0, UI) == 0
        assert machine.call(event, 0, machine.action("photos")) == 0
        assert machine.call(render, 0, UI) == 0 and machine.reads == [b"", b"photos"]
        assert machine.call(event, 0, machine.action("note.txt")) == 0
        assert machine.call(render, 1, UI) == 0
        assert ("路径", "/data/photos/note.txt", 0) in machine.rows
        assert machine.call(event, 1, machine.action("查看内容")) == 0
        assert machine.call(render, 2, UI) == 0 and machine.pages_requested == [1, 2]
        assert (SAMPLE.decode(), "", 0) in machine.rows
        assert machine.call(deactivate) == 0 and machine.call(render, 0, UI) == 0xFFFFFFFF
    print("N67 Cube ARM checks passed: materialization at two bases, subdirectory, file information, preview and stop")


def verify_resource_abi(ap):
    machine = CubeMachine(ap)
    symbols = {entry["name"]: entry["address"] for entry in machine.bindings}
    slot = symbols["nuttx_running_task"]
    scratch = 0x20006000
    directory = scratch + 0x100
    path = b"/data/cube/fixture\0"
    inode, operations = scratch + 0x180, scratch + 0x200
    mkdir_callback, rmdir_callback = scratch + 0x300, scratch + 0x304
    machine.cpu.mem_write(directory, path)
    machine.cpu.mem_write(inode + 0xE, struct.pack("<HI", 3, operations))
    machine.cpu.mem_write(operations + 0x50, struct.pack("<2I", mkdir_callback | 1, rmdir_callback | 1))

    for location in (scratch + 0x400, scratch + 0x800):
        tls, group = location + 0x100, location + 0x200
        machine.cpu.mem_write(location + 0x44, struct.pack("<I", tls))
        machine.cpu.mem_write(tls, struct.pack("<I", group))
        machine.cpu.mem_write(group + 0x50, struct.pack("<I", 0o027))
        machine.cpu.mem_write(slot, struct.pack("<I", location))
        machine.functions.pop(symbols["nuttx_errno_location"] & ~1, None)
        assert machine.call(symbols["nuttx_errno_location"]) == tls + 0x14

    def resolve(query, *_):
        assert machine.words(query)[0] == directory
        machine.cpu.mem_write(query + 4, struct.pack("<I", inode))
        machine.cpu.mem_write(query + 16, struct.pack("<I", directory + len(b"/data/")))
        return 0

    def mkdir(node, relative, mode, *_):
        assert node == inode and machine.string(relative) == "cube/fixture" and mode == 0o750
        return 0

    def rmdir(node, relative, *_):
        assert node == inode and machine.string(relative) == "cube/fixture"
        return -39

    for name in ("nuttx_mkdir", "nuttx_rmdir"):
        machine.functions.pop(symbols[name] & ~1)
    machine.callbacks.update({0x0C379FFC: resolve, 0x0C379D84: lambda *_: 0,
                              mkdir_callback: mkdir, rmdir_callback: rmdir})
    assert machine.call(symbols["nuttx_mkdir"], directory, 0o777) == 0
    assert machine.call(symbols["nuttx_rmdir"], directory) == 0xFFFFFFFF
    assert machine.words(tls + 0x14) == (39,)
    print("N67 native task identity, mkdir umask and rmdir errno passed against modeled mount operations")


if __name__ == "__main__":
    main()
