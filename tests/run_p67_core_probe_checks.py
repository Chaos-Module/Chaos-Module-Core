#!/usr/bin/env python3
"""Run the Core probe, both ARM modules and the stock loader against simulated devices."""

import argparse
import hashlib
from pathlib import Path
import struct
import tomllib

from unicorn import UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_R1, UC_ARM_REG_SP

from run_p67_stock_module_checks import ROOT, TARGET, StockLoader

CORE = b"/p2/module.ko"
REQUEST = b"/data/chaos/p2.request"
RESULT = b"/data/chaos/p2.result"
HELLO = b"/data/chaos/p2-hello_world.ko"
FILES = b"/data/chaos/p2-file_management.ko"


class CoreProbe(StockLoader):
    def __init__(self, ap, files, directory):
        super().__init__(ap)
        self.files = {**files, b"/data": directory}
        self.handles = {}
        self.opened = []
        self.app = (0, 0)
        self.timers = {}
        self.worker = None
        self.directory_reads = 0
        self.ui_phase = False
        services = {
            0x0C1D0A28: self.open,
            0x0C1B9D80: self.close,
            0x0C1D2640: self.write,
            0x0CA69934: self.lookup_app,
            0x0CA6A30C: self.install_app,
            0x0C513A44: self.add_launcher,
            0x0C587ED0: self.create_timer,
            0x0C588C08: self.delete_timer,
            0x0C205D1C: self.get_priority,
            0x0C205E0C: lambda: 0,
            0x0C209770: self.spawn,
        }
        self.services.update(services)
        for address in services:
            self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=address, end=address)

    def open(self, pointer, flags):
        path = self.name(pointer)
        self.opened.append((path, flags))
        if path == CORE:
            self.files[CORE] = self.image
        if flags == 0x26:
            self.files[path] = b""
        elif path not in self.files:
            return -1
        fd = next(fd for fd in range(3, 20) if fd not in self.handles)
        self.handles[fd] = (path, 0)
        return fd

    def read(self, fd, target, length):
        path, offset = self.handles[fd]
        if path == b"/data":
            assert self.ui_phase and length == 98
            self.directory_reads += 1
        data = self.files[path][offset:offset + length]
        if data:
            self.cpu.mem_write(target, data)
        self.handles[fd] = (path, offset + len(data))
        return len(data)

    def write(self, fd, source, length):
        path, offset = self.handles[fd]
        assert path in (REQUEST, RESULT)
        assert offset == len(self.files[path])
        count = min(length, 7)
        self.files[path] += bytes(self.cpu.mem_read(source, count))
        self.handles[fd] = (path, offset + count)
        return count

    def close(self, fd):
        del self.handles[fd]
        return 0

    def seek(self, fd, _padding, offset, high):
        path, _old = self.handles[fd]
        assert high == 0 and offset <= len(self.files[path])
        self.handles[fd] = (path, offset)
        self.cpu.reg_write(UC_ARM_REG_R1, 0)
        return offset

    def stat(self, fd, out):
        path, _offset = self.handles[fd]
        self.cpu.mem_write(out, bytes(0x60))
        self.cpu.mem_write(out + 0x20, struct.pack("<Q", len(self.files[path])))
        return 0

    def create_timer(self, callback, period, context):
        assert callback & 1 and context == 0 and period in (50, 150, 400)
        handle = self.alloc(4)
        self.timers[handle] = (callback, period)
        return handle

    def delete_timer(self, handle):
        assert self.ui_phase
        del self.timers[handle]
        return self.free(handle)

    def tick(self, period):
        handle, callback = next((key, fn) for key, (fn, rate) in self.timers.items() if rate == period)
        self.ui_phase = True
        self.call(callback, handle)
        self.ui_phase = False

    def lookup_app(self, app_id):
        return self.app[1] if self.app[0] == app_id else 0

    def install_app(self, descriptor, pages, count):
        assert self.ui_phase and pages and count == 3
        app_id, = struct.unpack("<H", self.cpu.mem_read(descriptor + 16, 2))
        self.app = (app_id, descriptor)
        return 0

    def add_launcher(self, app_id):
        assert self.ui_phase and self.lookup_app(app_id)
        return 0

    def get_priority(self, pid, out):
        assert pid == 0
        self.cpu.mem_write(out, struct.pack("<I", 100))
        return 0

    def spawn(self, name, entry, actions, attributes):
        assert self.ui_phase and self.name(name) == b"chaos.p2" and actions == 0
        assert entry & 1 and self.worker is None
        stack_size, = struct.unpack("<I", self.cpu.mem_read(attributes + 12, 4))
        assert stack_size == 8192
        assert bytes(self.cpu.mem_read(self.cpu.reg_read(UC_ARM_REG_SP), 8)) == bytes(8)
        self.worker = entry
        return 4

    def run_probe(self, image):
        assert self.load(image, b"chaos_core_probe") in self.allocations
        self.tick(50)
        self.tick(150)
        assert RESULT not in self.files and self.directory_reads == 0
        assert self.worker is not None and self.call(self.worker, 0, 0) == 0
        assert RESULT not in self.files and self.directory_reads == 0
        self.tick(150)
        assert not self.handles
        return self.files.get(RESULT)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    parser.add_argument("probe", type=Path)
    args = parser.parse_args()
    profile = tomllib.loads((ROOT / "firmwares" / TARGET / "profile.toml").read_text(encoding="utf-8"))
    ap = args.ap.read_bytes()
    assert hashlib.sha256(ap).hexdigest() == profile["ap_sha256"]
    image = (args.probe / "chaos_core.ko").read_bytes()
    packages = {path: (args.probe / path.decode().rsplit("/", 1)[-1]).read_bytes() for path in (HELLO, FILES)}
    directory = b"".join(struct.pack("<B97s", kind, name) for kind, name in
                         [(4, b"."), (4, b".."), (4, b"photos"), (8, b"notes.txt")])

    loader = CoreProbe(ap, {REQUEST: b"1\n", **packages}, directory)
    assert loader.run_probe(image) == b"hello_world=active\nHello, Chaos!\nfile_management=active\n/data\nphotos/\nnotes.txt\n"
    assert loader.files[REQUEST] == b"0\n" and loader.directory_reads == 5

    corrupt = b"X" + packages[FILES][1:]
    loader = CoreProbe(ap, {REQUEST: b"1", **packages, FILES: corrupt}, directory)
    assert loader.run_probe(image) == b"hello_world=active\nHello, Chaos!\nfile_management=unverified\n\n"
    assert loader.opened.count((FILES, 1)) == 1 and loader.directory_reads == 0

    loader = CoreProbe(ap, {REQUEST: b"1", **packages}, directory[:-1])
    assert loader.run_probe(image) == b"hello_world=active\nHello, Chaos!\nfile_management=activation_failed\n\n"

    loader = CoreProbe(ap, {REQUEST: b"1\nextra", **packages}, directory)
    assert loader.run_probe(image) is None
    assert loader.files[REQUEST] == b"1\nextra" and (HELLO, 1) not in loader.opened
    print("Core probe verified original loader, UI handoff, directory records, and invalid inputs.")


if __name__ == "__main__":
    main()
