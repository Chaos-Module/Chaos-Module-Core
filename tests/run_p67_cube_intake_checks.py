#!/usr/bin/env python3
"""Run the P67 Core Cube intake with the original loader and a modeled VFS."""

import argparse
import hashlib
import json
from pathlib import Path
import struct

from unicorn.arm_const import UC_ARM_REG_SP

from run_p67_core_probe_checks import CoreProbe
from run_p67_stock_module_checks import ROOT


class CubeProbe(CoreProbe):
    def __init__(self, ap, package):
        super().__init__(ap, {}, b"")
        self.package = package
        self.paths = {key: package[key].encode("ascii") for key in
                      ("inbox", "claimed", "stage", "published", "status", "status_stage")}
        self.worker_instruction_budget = 30_000_000

    def boot(self, image):
        assert self.load(image, b"chaos_core_cube") in self.allocations
        self.tick(50)
        assert self.worker is not None
        assert self.advance() == 1_000_000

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
        if path in (self.paths["claimed"], self.paths["stage"]):
            length = min(91, length)
        return super().read(fd, target, length)

    def rename(self, source, destination):
        if self.name(source) not in self.files:
            return -1
        return super().rename(source, destination)

    def write(self, fd, source, length):
        path, offset = self.handles[fd]
        assert path in (self.paths["stage"], self.paths["status_stage"])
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
    probe = CubeProbe(ap, package)
    probe.boot((args.build / "chaos_core.ko").read_bytes())
    paths = probe.paths
    assert paths["status"] not in probe.files and paths["published"] not in probe.files

    probe.files[paths["inbox"]] = contents[:-1]
    assert probe.advance() == 1_000_000
    probe.assert_status(b"unverified\n")
    assert paths["published"] not in probe.files and paths["claimed"] not in probe.files

    probe.files[paths["inbox"]] = contents
    assert probe.advance() == 1_000_000
    probe.assert_status(b"verified\n")
    assert probe.files[paths["published"]] == contents
    assert paths["inbox"] not in probe.files and paths["claimed"] not in probe.files

    probe.files[paths["inbox"]] = bytes([contents[0] ^ 1]) + contents[1:]
    assert probe.advance() == 1_000_000
    probe.assert_status(b"unverified\n")
    assert probe.files[paths["published"]] == contents

    probe.files[paths["inbox"]] = contents + b"tail"
    assert probe.advance() == 1_000_000
    probe.assert_status(b"unverified\n")
    assert probe.files[paths["published"]] == contents

    probe.files[paths["claimed"]] = contents
    probe.corrupt_writes.add(paths["stage"])
    assert probe.advance() == 1_000_000
    probe.assert_status(b"io_error\n")
    assert probe.files[paths["claimed"]] == contents
    assert probe.files[paths["published"]] == contents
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
    print("P67 Cube intake passed: native Core, short IO, SHA-256, truncation, trailing bytes, readback, retry")


if __name__ == "__main__":
    main()
