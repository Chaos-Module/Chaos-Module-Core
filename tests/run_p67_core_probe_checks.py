#!/usr/bin/env python3
"""Run the Core probe, both ARM modules and the stock loader against simulated devices."""

import argparse
import hashlib
import json
from pathlib import Path
import struct
import tomllib

from unicorn import UC_HOOK_CODE
from unicorn.arm_const import (
    UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_SP, UC_ARM_REG_XPSR,
)

from run_p67_stock_module_checks import RETURN, ROOT, SCRATCH, TARGET, StockLoader

CORE = b"/p2/module.ko"
REQUEST = b"/data/chaos/p2.request"
RESULT = b"/data/chaos/p2.result"
RESULT_STAGE = RESULT + b".stage"
CATALOG = b"/data/chaos/p2.catalog"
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
        self.worker_context = None
        self.sleep_interval = 0
        self.rename_failures = set()
        self.unlink_failures = set()
        self.corrupt_writes = set()
        self.deactivate_calls = 0
        self.fail_deactivate = False
        self.directory_reads = 0
        self.ui_phase = False
        services = {
            0x0C1D0A28: self.open,
            0x0C1B9D80: self.close,
            0x0C1D2640: self.write,
            0x0C1D2444: self.unlink,
            0x0C1D12E8: self.rename,
            0x0CA69934: self.lookup_app,
            0x0CA6A30C: self.install_app,
            0x0C513A44: self.add_launcher,
            0x0C587ED0: self.create_timer,
            0x0C588C08: self.delete_timer,
            0x0C205D1C: self.get_priority,
            0x0C205E0C: lambda: 0,
            0x0C209770: self.spawn,
            0x0C1F5D0C: self.sleep,
        }
        self.services.update(services)
        for address in services:
            self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=address, end=address)

    def open(self, pointer, flags):
        path = self.name(pointer)
        self.opened.append((path, flags))
        if path == CORE:
            self.files[CORE] = self.image
        if flags == 0x1026:
            self.files[path] = b""
        elif path not in self.files:
            return -2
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
        assert path in (RESULT_STAGE, CATALOG + b".stage") or (
            path.startswith(b"/data/chaos/p2-") and path.endswith(b".ko.stage")
        )
        assert offset == len(self.files[path])
        count = min(length, 37)
        data = bytes(self.cpu.mem_read(source, count))
        if path in self.corrupt_writes:
            data = bytes([data[0] ^ 1]) + data[1:]
        self.files[path] += data
        self.handles[fd] = (path, offset + count)
        return count

    def unlink(self, pointer):
        assert not self.ui_phase
        path = self.name(pointer)
        if path in self.unlink_failures:
            self.cpu.mem_write(SCRATCH + 0x200, struct.pack("<i", 5))
            return -1
        if path not in self.files:
            self.cpu.mem_write(SCRATCH + 0x200, struct.pack("<i", 2))
            return -1
        del self.files[path]
        return 0

    def rename(self, source, dest):
        assert not self.ui_phase
        source, dest = self.name(source), self.name(dest)
        if dest in self.rename_failures:
            return -1
        self.files[dest] = self.files.pop(source)
        return 0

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

    def boot(self, image):
        assert self.load(image, b"chaos_core_probe") in self.allocations
        self.tick(50)
        assert self.worker is not None
        self.tick(150)
        assert self.advance() == 1_000_000
        assert RESULT not in self.files

    def sleep(self, microseconds):
        assert not self.ui_phase and microseconds in (50_000, 1_000_000)
        self.sleep_interval = microseconds
        self.cpu.emu_stop()
        return 0

    def advance(self):
        if self.worker_context is None:
            self.cpu.reg_write(UC_ARM_REG_R0, 0)
            self.cpu.reg_write(UC_ARM_REG_R1, 0)
            self.cpu.reg_write(UC_ARM_REG_SP, SCRATCH + 0xA000)
            self.cpu.reg_write(UC_ARM_REG_LR, RETURN | 1)
            self.cpu.reg_write(UC_ARM_REG_XPSR, 0x1000000)
            pc = self.worker
        else:
            self.cpu.context_restore(self.worker_context)
            pc = self.cpu.reg_read(UC_ARM_REG_PC)
        self.sleep_interval = 0
        self.cpu.emu_start(pc | 1, RETURN, count=3_000_000)
        assert self.sleep_interval != 0
        self.worker_context = self.cpu.context_save()
        assert not self.handles
        return self.sleep_interval

    def request(self, nonce, action, module):
        token = f"{nonce:016x}".encode("ascii")
        self.files[REQUEST] = b" ".join((token, action, module)) + b"\n"
        while self.advance() == 50_000:
            self.tick(150)
        return token

    def expect_result(self, nonce, action, module, status, preview=b""):
        token = self.request(nonce, action, module)
        expected = b" ".join((token, module, status)) + b"\n" + preview
        assert self.files.get(RESULT) == expected, self.files.get(RESULT)

    def watch_deactivation(self, module):
        ident = module.ljust(32, b"\0")
        for address, length in self.allocations.items():
            if length >= 48 and self.cpu.mem_read(address + 8, 32) == ident:
                pointer, = struct.unpack("<I", self.cpu.mem_read(address + 44, 4))
                function = pointer & ~1
                self.services[function] = self.deactivate
                self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=function, end=function)
                return
        raise AssertionError(f"no resident image for {module!r}")

    def deactivate(self):
        assert self.ui_phase
        self.deactivate_calls += 1
        return -5 if self.fail_deactivate else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    parser.add_argument("probe", type=Path)
    args = parser.parse_args()
    profile = tomllib.loads((ROOT / "firmwares" / TARGET / "profile.toml").read_text(encoding="utf-8"))
    ap = args.ap.read_bytes()
    assert hashlib.sha256(ap).hexdigest() == profile["ap_sha256"]
    image = (args.probe / "chaos_core.ko").read_bytes()
    report = json.loads((args.probe / "build-report.json").read_text(encoding="utf-8"))
    assert report["target_id"] == TARGET and hashlib.sha256(image).hexdigest() == report["ko"]["sha256"]
    probe = report["p2_probe"]
    assert probe["protocol"] == 2 and probe["ap_sha256"] == profile["ap_sha256"]
    assert probe["request"].encode() == REQUEST and probe["result"].encode() == RESULT
    assert probe["catalog"].encode() == CATALOG
    packages = {}
    for module in probe["modules"]:
        package = (args.probe / module["artifact"]).read_bytes()
        assert module["sdk_abi"] == 2 and len(package) == module["size_bytes"]
        assert hashlib.sha256(package).hexdigest() == module["sha256"]
        deployed = module["inbox"].encode().removesuffix(b".incoming")
        packages[deployed] = package
    assert {HELLO, FILES} <= packages.keys()
    directory = b"".join(struct.pack("<B97s", kind, name) for kind, name in
                         [(4, b"."), (4, b".."), (4, b"photos"), (8, b"notes.txt")])

    settings = b"/data/chaos/file_management.cfg"
    user_file = b"/data/notes.txt"
    files_inbox = FILES + b".incoming"
    hello_inbox = HELLO + b".incoming"
    files_id, hello_id = b"file_management", b"hello_world"
    files_preview = b"/data\nphotos/\nnotes.txt"
    loader = CoreProbe(ap, {settings: b"config", user_file: b"user file"}, directory)
    loader.boot(image)
    catalog_header = f"chaos-core 2 {TARGET} {probe['ap_sha256']}\n"
    catalog_entries = "".join(f"{item['id']} {item['sha256']}\n" for item in probe["modules"])
    assert loader.files[CATALOG] == (catalog_header + catalog_entries).encode("ascii")

    for ordinal, module in enumerate(probe["modules"], 1):
        if module.get("origin") != "cube" or module["id"] != "cube_sample":
            continue
        module_id = module["id"].encode("ascii")
        inbox = module["inbox"].encode("ascii")
        deployed = inbox.removesuffix(b".incoming")
        nonce = 1000 + ordinal * 10
        loader.files[inbox] = packages[deployed]
        expected = module["name"].encode("utf-8")
        loader.expect_result(nonce, b"enable", module_id, b"active", expected)
        assert loader.files[deployed] == packages[deployed]
        loader.expect_result(nonce + 1, b"disable", module_id, b"disabled")
        assert deployed not in loader.files
        loader.expect_result(nonce + 2, b"enable", module_id, b"delivery_required")
        loader.files[inbox] = packages[deployed]
        loader.expect_result(nonce + 3, b"enable", module_id, b"active", expected)
        assert loader.opened.count((deployed, 1)) == 1
        del loader.files[RESULT]
        print("Approved Cube sample loaded, released its files, and accepted fresh redelivery.")

    # A partial upload is inert until the sender publishes a valid request.
    loader.files[files_inbox] = packages[FILES][:100]
    assert loader.advance() == 1_000_000 and RESULT not in loader.files and FILES not in loader.files
    loader.request(1, b"disable", b"../notes.txt")
    assert loader.files[user_file] == b"user file" and RESULT not in loader.files
    loader.expect_result(2, b"enable", files_id, b"unverified")

    loader.files[files_inbox] = b"X" + packages[FILES][1:]
    loader.expect_result(3, b"enable", files_id, b"unverified")
    loader.files[files_inbox] = packages[FILES]
    loader.corrupt_writes.add(FILES + b".stage")
    loader.expect_result(4, b"enable", files_id, b"unverified")
    loader.corrupt_writes.clear()
    assert (FILES, 1) not in loader.opened and loader.directory_reads == 0

    # Result publication is retriable with the same already-applied operation.
    old_result = loader.files[RESULT]
    loader.rename_failures.add(RESULT)
    loader.files[hello_inbox] = packages[HELLO]
    token = loader.request(5, b"enable", hello_id)
    assert loader.files[RESULT] == old_result and loader.files[HELLO] == packages[HELLO]
    loader.rename_failures.clear()
    assert loader.advance() == 1_000_000
    assert loader.files[RESULT] == token + b" hello_world active\nHello, Chaos!"
    assert loader.opened.count((HELLO, 1)) == 1

    loader.files[files_inbox] = packages[FILES]
    loader.expect_result(6, b"enable", files_id, b"active", files_preview)
    assert loader.directory_reads == 5 and loader.files[FILES] == packages[FILES]
    assert files_inbox not in loader.files and FILES + b".stage" not in loader.files

    loader.watch_deactivation(files_id)
    loader.fail_deactivate = True
    loader.expect_result(7, b"disable", files_id, b"stop_failed")
    assert FILES in loader.files and loader.deactivate_calls == 1

    loader.fail_deactivate = False
    loader.unlink_failures.add(FILES)
    loader.expect_result(8, b"disable", files_id, b"cleanup_pending")
    assert FILES in loader.files and loader.deactivate_calls == 2
    loader.expect_result(81, b"status", files_id, b"inactive_with_files")
    loader.unlink_failures.clear()
    loader.expect_result(9, b"disable", files_id, b"disabled")
    assert FILES not in loader.files and loader.deactivate_calls == 2
    assert loader.files[settings] == b"config" and loader.files[user_file] == b"user file"
    assert loader.files[HELLO] == packages[HELLO]
    token = loader.request(901, b"status", b"*")
    header, *rows = loader.files[RESULT].splitlines()
    assert header == token + b" * statuses"
    assert b"file_management disabled" in rows and b"hello_world active" in rows
    assert len(rows) == len(probe["modules"])
    loader.expect_result(91, b"status", files_id, b"disabled")
    loader.expect_result(92, b"status", hello_id, b"active", b"Hello, Chaos!")

    loader.expect_result(10, b"enable", files_id, b"delivery_required")
    loader.files[files_inbox] = packages[FILES]
    loader.rename_failures.add(FILES)
    loader.expect_result(11, b"enable", files_id, b"deployment_failed")
    assert FILES not in loader.files and FILES + b".stage" not in loader.files
    loader.rename_failures.clear()
    loader.files[files_inbox] = packages[FILES]
    loader.expect_result(12, b"enable", files_id, b"active", files_preview)
    assert loader.files[FILES] == packages[FILES] and loader.opened.count((FILES, 1)) == 1
    loader.expect_result(121, b"status", files_id, b"active", files_preview)

    # Reconstruct disk state after restarting Core and keep the installed image inert.
    persisted = {key: loader.files[key] for key in (FILES, settings, user_file)}
    restarted = CoreProbe(ap, persisted, directory)
    restarted.boot(image)
    restarted.expect_result(122, b"status", files_id, b"inactive_with_files")
    assert (FILES, 1) not in restarted.opened
    restarted.expect_result(123, b"disable", files_id, b"disabled")
    assert FILES not in restarted.files and restarted.files[user_file] == b"user file"

    loader.expect_result(13, b"disable", files_id, b"disabled")
    loader.files[b"/data"] = directory[:-1]
    loader.files[files_inbox] = packages[FILES]
    loader.expect_result(14, b"enable", files_id, b"activation_failed")
    assert FILES not in loader.files
    print("Live Core delivery, refusal paths, release, and fresh redelivery passed with the original loader.")


if __name__ == "__main__":
    main()
