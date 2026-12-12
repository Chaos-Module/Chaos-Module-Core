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
FILES = b"/data/chaos/plugin/file_management/module.elf"
REGISTRATION = b"/data/chaos/core-registration.state"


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
            # Screen palm refresh: Core's Cube host extension writes the RAM
            # byte at 0x2013F43A and calls this firmware routine. The model
            # returns immediately; the byte itself stays observable.
            0x0CA714B4: lambda: 0,
        }
        self.services.update(services)
        for address in services:
            self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=address, end=address)

    def open(self, pointer, flags):
        path = self.name(pointer)
        self.opened.append((path, flags))
        if path==b'/data/chaos/plugin':
            if getattr(self,'scan_error',False):
                self.cpu.mem_write(SCRATCH+0x200,struct.pack('<I',5));return -1
            prefix=path+b'/'
            folders=sorted({p[len(prefix):].split(b'/')[0] for p in self.files if p.startswith(prefix) and b'/' in p[len(prefix):]})
            self.files[path]=b''.join(struct.pack('<B97s',4,name) for name in folders)
        if path == CORE:
            self.files[CORE] = self.image
        if flags == 0x1026 or (path == REGISTRATION and flags == 0x26):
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
        assert path in (RESULT_STAGE, CATALOG + b".stage", REGISTRATION) or (
            path.startswith(b"/data/chaos/plugin/") and path.endswith(b"/module.elf.stage")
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
        assert self.ui_phase and pages and count == 5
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
        self.cpu.emu_start(pc | 1, RETURN, count=getattr(self, "worker_instruction_budget", 3_000_000))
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
    assert FILES in packages
    directory=b''.join(struct.pack('<B97s',kind,name) for kind,name in
        [(4,b'.'),(4,b'..'),(4,b'photos'),(8,b'notes.txt')])
    settings=b'/data/chaos/file_management.cfg';user_file=b'/data/notes.txt'
    ident=b'file_management';inbox=FILES+b'.incoming';preview=b'/data\nphotos/\nnotes.txt'
    loader=CoreProbe(ap,{settings:b'config',user_file:b'user file'},directory)
    loader.boot(image)
    catalog_header=f"chaos-core 2 {TARGET} {probe['ap_sha256']}\n"
    assert loader.files[CATALOG]==(catalog_header+''.join(f"{m['id']} {m['sha256']}\n" for m in probe['modules'])).encode()
    loader.files[inbox]=packages[FILES][:100]
    assert loader.advance()==1_000_000 and RESULT not in loader.files
    loader.request(1,b'disable',b'../notes.txt')
    assert RESULT not in loader.files and loader.files[user_file]==b'user file'
    loader.expect_result(2,b'enable',ident,b'unverified')
    loader.files[inbox]=b'X'+packages[FILES][1:]
    loader.expect_result(3,b'enable',ident,b'unverified')
    loader.files[inbox]=packages[FILES]
    loader.corrupt_writes.add(FILES+b'.stage')
    loader.expect_result(4,b'enable',ident,b'unverified')
    loader.corrupt_writes.clear()
    assert (FILES,1) not in loader.opened
    old=loader.files[RESULT]
    loader.rename_failures.add(RESULT);loader.files[inbox]=packages[FILES]
    token=loader.request(5,b'enable',ident)
    assert loader.files[RESULT]==old and loader.files[FILES]==packages[FILES]
    loader.rename_failures.clear();loader.advance()
    assert loader.files[RESULT]==token+b' file_management active\n'+preview
    assert loader.opened.count((FILES,1))==1
    loader.expect_result(6,b'enable',ident,b'already_active')
    loader.watch_deactivation(ident);loader.fail_deactivate=True
    loader.expect_result(7,b'disable',ident,b'stop_failed')
    assert FILES in loader.files
    loader.fail_deactivate=False;loader.unlink_failures.add(FILES)
    loader.expect_result(8,b'disable',ident,b'cleanup_pending')
    loader.expect_result(81,b'status',ident,b'inactive_with_files')
    loader.unlink_failures.clear();loader.expect_result(9,b'disable',ident,b'disabled')
    assert FILES not in loader.files and loader.files[settings]==b'config' and loader.files[user_file]==b'user file'
    token=loader.request(901,b'status',b'*')
    assert loader.files[RESULT].splitlines()[0]==token+b' * statuses'
    assert b'file_management disabled' in loader.files[RESULT].splitlines()
    loader.expect_result(10,b'enable',ident,b'delivery_required')
    loader.files[inbox]=packages[FILES];loader.rename_failures.add(FILES)
    loader.expect_result(11,b'enable',ident,b'deployment_failed')
    loader.rename_failures.clear();loader.files[inbox]=packages[FILES]
    loader.expect_result(12,b'enable',ident,b'active',preview)
    assert loader.opened.count((FILES,1))==1
    loader.expect_result(13,b'disable',ident,b'disabled')
    # A simulator may place module.elf directly; no incoming file/request is
    # needed beyond enable. Restarted Core still validates before native load.
    restarted=CoreProbe(ap,{FILES:packages[FILES],user_file:b'user file'},directory)
    restarted.boot(image)
    restarted.expect_result(14,b'status',ident,b'inactive_with_files')
    restarted.expect_result(15,b'enable',ident,b'active',preview)
    assert restarted.opened.count((FILES,1))==1
    print('Original P67 loader: new plugin paths, corrupt upload refusal, enable/stop/retry, direct-file load passed.')


if __name__=='__main__':main()
