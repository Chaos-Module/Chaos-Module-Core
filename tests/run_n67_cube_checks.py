#!/usr/bin/env python3
"""Run the N67 materializer and FileManagement Cube on ARM with modeled UI callbacks."""

import argparse
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import tomllib
from zipfile import ZipFile

from elftools.elf.elffile import ELFFile
from run_n67_core_checks import Machine, ROOT
from run_n67_module_checks import ModuleMachine
from toolchain.cube_package import read_verified_package
from toolchain.n67_loader import EntryKind, build_bundle, validate_cube_bundle
from unicorn import UC_HOOK_CODE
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
        functions = (self.open_page, self.redraw, self.row, self.directory, self.preview,
                     self.read_at, self.show_image, self.confirm_delete, self.remove_file,
                     self.navigate)
        addresses = tuple(TRAPS + 4 * index for index in range(len(functions)))
        self.callbacks = dict(zip(addresses, functions))
        open_page, redraw, row, directory, preview, read_at, show_image, confirm_delete, \
            remove_file, navigate = (address | 1 for address in addresses)
        # Full host table: the palm tail raised it from 20 to 36 bytes.
        self.cpu.mem_write(HOST, struct.pack("<9I", 36, 1, OWNER, open_page, redraw, 0, 0, 0, 0))
        # The local file manager extends the UI table with the viewer callbacks.
        self.cpu.mem_write(UI, struct.pack("<12I", 48, 1, OWNER, PARENT, row, directory, preview,
                                           read_at, show_image, confirm_delete, remove_file,
                                           navigate))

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

    def read_at(self, owner, path, length, offset, *_):
        output, count = self.words(self.cpu.reg_read(UC_ARM_REG_SP), 2)
        assert owner == OWNER and bytes(self.cpu.mem_read(path, length)) == b"photos/note.txt"
        assert offset == 0 and 0 < count <= 2049
        body = SAMPLE[:count]
        self.cpu.mem_write(output, body)
        return len(body)

    def show_image(self, owner, path, length):
        assert owner == OWNER
        return 0

    def confirm_delete(self, owner, path, length, action):
        assert owner == OWNER
        return 0

    def remove_file(self, owner, path, length):
        assert owner == OWNER
        return 0

    def navigate(self, owner, mode):
        assert owner == OWNER
        return 0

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
    parser.add_argument("--intake-build", type=Path)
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
        assert (size, magic, abi, pages) == (40, 0x31414243, 1, 0x80000006)
        assert machine.string(identifier) == "file_management"

        assert machine.call(activate, HOST) == 0
        assert machine.string(machine.call(title, 0)) == "文件管理"
        assert machine.call(render, 0, UI) == 0
        assert machine.call(event, 0, machine.action("photos")) == 0
        assert machine.call(render, 0, UI) == 0 and machine.reads == [b"", b"photos"]
        assert machine.call(event, 0, machine.action("note.txt")) == 0
        assert machine.call(render, 1, UI) == 0
        assert ("路径", "/data/photos/note.txt", 0) in machine.rows
        assert machine.call(event, 1, machine.action("查看文件(文本)")) == 0
        assert machine.call(render, 2, UI) == 0 and machine.pages_requested == [1, 2]
        assert (SAMPLE.decode(), "", 0) in machine.rows
        assert machine.call(deactivate) == 0 and machine.call(render, 0, UI) == 0xFFFFFFFF
    print("N67 Cube ARM checks passed: materialization at two bases, subdirectory, file information, preview and stop")
    if args.intake_build:
        verify_core_intake(ap, profile, args.intake_build)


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


class IntakeMachine(ModuleMachine):
    def __init__(self, ap, module_path):
        super().__init__(ap)
        self.cpu.hook_del(self.firmware_hook)
        for address in self.functions:
            self.cpu.hook_add(UC_HOOK_CODE, self.hook, begin=address, end=address)
        self.page_count = 8  # Includes ChaosConnect and its approval page.
        self.task_slot = next(s["address"] for s in self.bindings if s["name"] == "nuttx_running_task")
        self.directories = {"/data", "/data/photos"}
        self.files["/data/photos/note.txt"] = SAMPLE
        self.files["/data/chaos/agreement.cfg"] = sha256(
            (Path(__file__).resolve().parents[1] / "core/src/agreement.txt").read_bytes()
        ).digest()
        self.module_path = module_path
        self.open_number_to_corrupt = None
        self.module_opens = 0

    def owner(self, ui):
        self.cpu.mem_write(self.task_slot, struct.pack("<I", 0x20004100 if ui else 0x20004200))

    def advance(self):
        self.owner(False)
        return super().advance()

    def tick(self, period):
        self.owner(True)
        super().tick(period)

    def hook(self, uc, address, size, data):
        name = self.functions.get(address)
        a, b, c, _ = self.args()
        if name == "nuttx_open":
            path = self.string(a)
            if b == 0x1C01:
                if path not in self.directories:
                    return self.ret(-2)
                children = sorted(entry for entry in self.directories | self.files.keys()
                                  if entry.rsplit("/", 1)[0] == path)
                self.next_fd += 1
                fd = self.next_fd
                key = f"@directory{fd}"
                self.files[key] = b"".join(struct.pack("<B97s", 4 if child in self.directories else 8,
                                                       child.rsplit("/", 1)[1].encode()) for child in children)
                self.handles[fd] = [key, 0]
                return self.ret(fd)
            if path == self.module_path:
                self.module_opens += 1
                if self.module_opens == self.open_number_to_corrupt:
                    body = self.files[path]
                    self.files[path] = body[:-1] + bytes([body[-1] ^ 1])
        elif name == "nuttx_close":
            path, _ = self.handles[a]
            if path.startswith("@directory"):
                del self.files[path]
        elif name == "nuttx_mkdir":
            path = self.string(a)
            assert self.phase == "worker" and b == 0o700 and path.rsplit("/", 1)[0] in self.directories
            if path in self.files or path in self.directories:
                uc.mem_write(self.errno, struct.pack("<i", 17))
                return self.ret(-1)
            self.directories.add(path)
            return self.ret(0)
        elif name == "nuttx_rmdir":
            path = self.string(a)
            assert self.phase == "worker" and path in self.directories
            if any(child.startswith(path + "/") for child in self.directories | self.files.keys()):
                uc.mem_write(self.errno, struct.pack("<i", 39))
                return self.ret(-1)
            self.directories.remove(path)
            return self.ret(0)
        elif name == "nuttx_rename":
            source, target = self.string(a), self.string(b)
            if source in self.directories:
                assert self.phase == "worker" and target not in self.directories
                for child in tuple(self.directories):
                    if child == source or child.startswith(source + "/"):
                        self.directories.remove(child)
                        self.directories.add(target + child[len(source):])
                for child in tuple(self.files):
                    if child.startswith(source + "/"):
                        self.files[target + child[len(source):]] = self.files.pop(child)
                return self.ret(0)
        return super().hook(uc, address, size, data)

    def titles(self):
        return {node["text"] for node in self.nodes.values() if node["text"]}

    def select(self, title):
        target, = (node["parent"] for node in self.nodes.values()
                   if node["text"] == title and self.nodes[node["parent"]]["events"])
        self.click(target)
        self.tick(150)


def verify_core_intake(ap, profile, directory):
    report = json.loads((directory / "build-report.json").read_text(encoding="utf-8"))
    package = next(p for p in report["cube_intake"]["packages"] if p["id"] == "file_management")
    verified, archive = read_verified_package(directory / package["artifact"], profile)
    assert verified["deployment"] == package["deployment"]
    module_path = package["module_path"]
    machine = IntakeMachine(ap, module_path)
    bundle = (directory / "assets/chaos_core.n67b").read_bytes()
    resources = {"n67-stage1.bin": (directory / "assets/n67-stage1.bin").read_bytes()}
    assert machine.stage(resources, bundle)[0] == 0 and machine.driver
    machine.phase = "ui"
    machine.owner(True)
    command = 0x20003000
    machine.cpu.mem_write(command, b"R")
    assert machine.call(machine.words(machine.driver + 12)[0], 0, command, 1) == 1
    assert machine.worker and set(machine.pages) == {0, 1, 2, 3, 7, 8}
    machine.mount(3)
    assert "暂无已启用功能" in machine.titles()

    def run_worker():
        assert machine.advance() == 1_000_000

    def request(operation, result):
        machine.files[package[operation]] = b"1"
        run_worker()
        machine.tick(150)
        run_worker()
        assert machine.files[package["load_result"]] == result, machine.files[package["load_result"]]

    machine.files[package["inbox"]] = archive[:-1]
    run_worker()
    assert machine.files[package["status"]] == b"unverified\n" and module_path not in machine.files
    machine.files[package["inbox"]] = archive
    run_worker()
    assert machine.files[package["status"]] == b"verified\n"
    allocation_count = len(machine.allocations)

    # Replace bytes after the first digest read. N67 must re-verify the
    # actual memory buffer before materializing it or allocating executable RAM.
    machine.open_number_to_corrupt = machine.module_opens + 2
    request("load_request", b"load_failed\n")
    assert len(machine.allocations) == allocation_count and "文件管理" not in machine.titles()
    machine.files[package["inbox"]] = archive
    run_worker()
    request("load_request", b"active\n")
    assert len(machine.allocations) == allocation_count + 1
    for entry in package["resources"]:
        target = package["data_directory"] + "/" + entry["path"]
        if "offset" in entry:
            assert sha256(machine.files[target]).hexdigest() == entry["sha256"]
        else:
            assert target in machine.directories
    settings = package["settings_directory"] + "/preferences"
    assert package["settings_directory"] in machine.directories
    machine.files[settings] = b"preserve"
    machine.select("文件管理")
    machine.select("photos")
    machine.select("note.txt")
    machine.select("查看文件(文本)")
    assert "文本查看" in machine.titles() and any(
        "N67 Cube text preview" in text.replace("\n", "") for text in machine.titles())
    request("disable_request", b"disabled\n")
    assert "文本查看" not in machine.titles() and "暂无已启用功能" in machine.titles()
    assert machine.files[settings] == b"preserve"
    assert not any(p.startswith(package["data_directory"] + "/resources") for p in machine.directories)
    assert module_path not in machine.files and package["published"] not in machine.files
    request("load_request", b"delivery_required\n")
    machine.files[package["inbox"]] = archive
    run_worker()
    request("load_request", b"active\n")
    assert len(machine.allocations) == allocation_count + 1 and machine.files[settings] == b"preserve"
    print("N67 Core Cube intake passed: reject, verified load, shared UI, disable and retransmission")


if __name__ == "__main__":
    main()
