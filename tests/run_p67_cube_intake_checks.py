#!/usr/bin/env python3
"""Run the P67 Core Cube intake with the original loader and a modeled VFS."""

import argparse
import hashlib
from io import BytesIO
import json
from pathlib import Path
import struct
from zipfile import ZipFile

from unicorn import UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_SP

from run_p67_core_probe_checks import CoreProbe
from run_p67_stock_module_checks import SCRATCH


class CubeProbe(CoreProbe):
    def __init__(self, ap, package):
        super().__init__(ap, {}, b"")
        self.package = package
        self.paths = {key: package[key].encode("ascii") for key in
                      ("inbox", "claimed", "stage", "published", "status", "status_stage",
                       "module_stage", "module_path", "load_request", "load_result", "load_result_stage")}
        self.worker_instruction_budget = 30_000_000
        self.registrations = []
        self.device_write = None
        self.reject_driver = False
        self.foreign_registration = False
        self.services[0x0C1AFF60] = self.register_driver
        self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=0x0C1AFF60, end=0x0C1AFF60)
        self.cpu.mem_write(0x200B24D4, struct.pack("<I", SCRATCH + 0x800))

    def boot(self, image):
        assert self.load(image, b"chaos_core_cube") in self.allocations
        self.tick(50)
        assert self.worker is not None
        assert self.advance() == 1_000_000

    def register_driver(self, name, operations, mode, private):
        assert self.name(name) == b"/dev/cube" and mode == 0o600 and private == 0
        assert self.device_write is None
        if self.reject_driver:
            return -17
        first, second, third, self.device_write, *others = struct.unpack(
            "<12I", self.cpu.mem_read(operations, 48))
        assert first == second == third == 0 and self.device_write & 1 and not any(others)
        self.files[b"/dev/cube"] = b""
        return 0

    def run_service(self, cpu, address, size, data):
        if address == 0x0C1D2640:
            fd = cpu.reg_read(UC_ARM_REG_R0)
            if self.handles[fd][0] == b"/dev/cube":
                assert self.device_write and cpu.reg_read(UC_ARM_REG_R2) == 16
                source = cpu.reg_read(UC_ARM_REG_R1)
                magic, descriptor, first, second = struct.unpack("<4sIII", cpu.mem_read(source, 16))
                assert magic == b"CBR1" and first == second == 0
                self.registrations.append(descriptor)
                if self.foreign_registration:
                    cpu.mem_write(0x200B24D4, struct.pack("<I", SCRATCH + 0x900))
                cpu.reg_write(UC_ARM_REG_R0, 0)
                cpu.reg_write(UC_ARM_REG_PC, self.device_write)
                return
        super().run_service(cpu, address, size, data)

    def install_app(self, descriptor, pages, count):
        assert self.ui_phase and pages and count == 4
        app_id, = struct.unpack("<H", self.cpu.mem_read(descriptor + 16, 2))
        self.app = (app_id, descriptor)
        return 0

    def spawn(self, name, entry, actions, attributes):
        assert self.ui_phase and self.name(name) == b"chaos.cube" and actions == 0
        assert entry & 1 and self.worker is None
        stack_size, = struct.unpack("<I", self.cpu.mem_read(attributes + 12, 4))
        assert stack_size == 8192
        assert bytes(self.cpu.mem_read(self.cpu.reg_read(UC_ARM_REG_SP), 8)) == bytes(8)
        self.worker = entry
        return 4

    def read(self, fd, target, length):
        path, _ = self.handles[fd]
        if path in (self.paths["claimed"], self.paths["stage"], self.paths["module_stage"]):
            length = min(91, length)
        return super().read(fd, target, length)

    def rename(self, source, destination):
        if self.name(source) not in self.files:
            return -1
        return super().rename(source, destination)

    def write(self, fd, source, length):
        path, offset = self.handles[fd]
        assert path in (self.paths["stage"], self.paths["status_stage"], self.paths["module_stage"],
                        self.paths["load_result_stage"])
        assert offset == len(self.files[path])
        count = min(length, 79)
        data = bytes(self.cpu.mem_read(source, count))
        if path in self.corrupt_writes and data:
            data = bytes([data[0] ^ 1]) + data[1:]
        self.files[path] += data
        self.handles[fd] = (path, offset + count)
        return count

    def assert_status(self, expected):
        assert self.files[self.paths["status"]] == expected, self.files[self.paths["status"]]
        assert self.paths["status_stage"] not in self.files
        assert self.paths["stage"] not in self.files
        assert self.paths["module_stage"] not in self.files

    def request_load(self, result):
        self.files[self.paths["load_request"]] = b""
        assert self.advance() == 1_000_000
        assert self.files[self.paths["load_result"]] == result
        assert self.paths["load_request"] not in self.files
        assert self.paths["load_result_stage"] not in self.files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    parser.add_argument("build", type=Path)
    args = parser.parse_args()
    ap = args.ap.read_bytes()
    report = json.loads((args.build / "build-report.json").read_text(encoding="utf-8"))
    assert report["target_id"] == "p67-3.101.043"
    assert hashlib.sha256(ap).hexdigest() == report["firmware_ap_sha256"]
    package, = report["cube_intake"]["packages"]
    contents = (args.build / package["artifact"]).read_bytes()
    assert hashlib.sha256(contents).hexdigest() == package["package_sha256"]
    with ZipFile(BytesIO(contents)) as archive:
        image = archive.read("module.ko")
    core = (args.build / "chaos_core.ko").read_bytes()
    probe = CubeProbe(ap, package)
    paths = probe.paths
    probe.files[paths["load_result"]] = b"registered\n"
    probe.boot(core)
    assert paths["load_result"] not in probe.files
    assert paths["status"] not in probe.files and paths["published"] not in probe.files

    probe.files[paths["inbox"]] = contents[:-1]
    assert probe.advance() == 1_000_000
    probe.assert_status(b"unverified\n")
    assert paths["published"] not in probe.files and paths["claimed"] not in probe.files
    assert paths["module_path"] not in probe.files

    probe.files[paths["inbox"]] = contents
    probe.rename_failures.add(paths["module_path"])
    assert probe.advance() == 1_000_000
    probe.assert_status(b"io_error\n")
    assert probe.files[paths["claimed"]] == contents
    assert paths["published"] not in probe.files and paths["module_path"] not in probe.files
    probe.rename_failures.clear()
    assert probe.advance() == 1_000_000
    probe.assert_status(b"verified\n")
    assert probe.files[paths["published"]] == contents
    assert probe.files[paths["module_path"]] == image
    assert paths["inbox"] not in probe.files and paths["claimed"] not in probe.files

    probe.files[paths["inbox"]] = bytes([contents[0] ^ 1]) + contents[1:]
    assert probe.advance() == 1_000_000
    probe.assert_status(b"unverified\n")
    assert probe.files[paths["published"]] == contents

    probe.files[paths["inbox"]] = contents + b"tail"
    assert probe.advance() == 1_000_000
    probe.assert_status(b"unverified\n")
    assert probe.files[paths["published"]] == contents

    for stage in ("stage", "module_stage"):
        probe.files[paths["claimed"]] = contents
        probe.corrupt_writes.add(paths[stage])
        assert probe.advance() == 1_000_000
        probe.assert_status(b"io_error\n")
        assert probe.files[paths["claimed"]] == contents
        assert probe.files[paths["published"]] == contents
        assert probe.files[paths["module_path"]] == image
        probe.corrupt_writes.clear()
        assert probe.advance() == 1_000_000
        probe.assert_status(b"verified\n")
        assert paths["claimed"] not in probe.files and probe.files[paths["published"]] == contents

    probe.files[paths["inbox"]] = contents
    probe.rename_failures.add(paths["published"])
    assert probe.advance() == 1_000_000
    probe.assert_status(b"io_error\n")
    assert probe.files[paths["claimed"]] == contents
    assert probe.files[paths["published"]] == contents
    probe.files[paths["inbox"]] = contents[:-1]
    probe.rename_failures.clear()
    assert probe.advance() == 1_000_000
    probe.assert_status(b"verified\n")
    assert paths["claimed"] not in probe.files and probe.files[paths["inbox"]] == contents[:-1]
    assert probe.advance() == 1_000_000
    probe.assert_status(b"unverified\n")
    assert probe.files[paths["published"]] == contents
    assert paths["claimed"] not in probe.files and paths["inbox"] not in probe.files
    assert probe.files[paths["module_path"]] == image
    assert not probe.registrations
    probe.files[paths["module_path"]] = bytes([image[0] ^ 1]) + image[1:]
    probe.request_load(b"unverified\n")
    assert not probe.registrations
    probe.files[paths["module_path"]] = image
    probe.request_load(b"registered\n")
    descriptor, = probe.registrations
    assert bytes(probe.cpu.mem_read(descriptor + 4, 4)) == b"CBA1"
    assert struct.unpack("<I", probe.cpu.mem_read(descriptor + 16, 4))[0] & 0xFFFF == 3
    probe.request_load(b"registered\n")
    assert probe.registrations == [descriptor]

    frame = SCRATCH + 0x1000
    probe.cpu.mem_write(frame, struct.pack("<4sIII", b"CBR1", descriptor, 0, 0))
    assert probe.call(probe.device_write, 0, frame, 16) == 0xFFFFFFF3

    foreign = CubeProbe(ap, package)
    foreign.foreign_registration = True
    foreign.boot(core)
    foreign.files[paths["inbox"]] = contents
    assert foreign.advance() == 1_000_000
    foreign.request_load(b"registration_failed\n")
    foreign.request_load(b"registration_failed\n")
    assert len(foreign.registrations) == 1

    collision = CubeProbe(ap, package)
    collision.reject_driver = True
    collision.boot(core)
    collision.request_load(b"driver_unavailable\n")
    assert not collision.registrations
    print("P67 Cube intake passed: verified image, retry, stock module load, Core CBR1 and duplicate rejection")


if __name__ == "__main__":
    main()
