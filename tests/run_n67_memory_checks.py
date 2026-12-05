#!/usr/bin/env python3
"""Run the exact N67 meminfo reader, then its compiled Chaos sampling/UI path.

Usage: python tests/run_n67_memory_checks.py <exact vela_ap.bin> [Cube Core build]
Heap statistics, snprintf and ROM memcpy are modeled; the firmware procfs instructions,
compiled module parser and Core UI execute unchanged. No device pass is implied.
"""
import hashlib
import json
import struct
import sys
from pathlib import Path

from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS, UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3, UC_ARM_REG_SP, UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_XPSR

AP_SHA256 = "3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f"


class Meminfo:
    def __init__(self, ap):
        self.cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
        for base in (0x0c080000, 0x2c080000):
            self.cpu.mem_map(base, 0x800000)
            self.cpu.mem_write(base, ap)
        self.cpu.mem_map(0x20000000, 0x200000)
        self.stop = 0x20001000
        self.file, self.output = 0x20018000, 0x20019000
        self.cpu.mem_write(self.file + 20, struct.pack('<I', 0x20018100))
        self.cpu.mem_write(0x200b83f4, struct.pack('<I', 0x20010000))
        # Synthetic statistics, not claimed as physical-device measurements.
        self.heaps = [
            ('Kmem', (1048576, 8, 20, 131072, 262144, 786432)),
            ('Umem', (16777216, 4, 10, 4194304, 6291456, 10485760)),
            ('img_cache', (13631488, 2, 12, 1048576, 8388608, 5242880)),
        ]
        self.stats = {}
        for index, (name, stats) in enumerate(self.heaps):
            node, text, heap = 0x20010000 + index * 16, 0x20011000 + index * 32, 0x20012000 + index * 16
            following = node + 16 if index < len(self.heaps) - 1 else 0
            self.cpu.mem_write(node, struct.pack('<III', text, heap, following))
            self.cpu.mem_write(text, name.encode() + b'\0')
            self.stats[heap] = stats
        self.formats = set()
        self.cpu.hook_add(UC_HOOK_CODE, self.hook)

    def string(self, address):
        return bytes(self.cpu.mem_read(address, 256)).split(b'\0')[0].decode()

    def hook(self, cpu, address, size, _):
        a, b, c, d = [cpu.reg_read(r) for r in (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3)]
        if address == 0x0c0f0900:  # mallinfo result by hidden first pointer
            cpu.mem_write(a, struct.pack('<6I', *self.stats[b]))
            result = a
        elif address == 0x0c4b49f0:  # ROM memcpy trampoline; ROM is outside the AP
            if c:
                cpu.mem_write(a, bytes(cpu.mem_read(b, c)))
            result = a
        elif address == 0x0c385628:  # procfs snprintf wrapper
            fmt = self.string(c)
            self.formats.add(fmt)
            args = [d, *struct.unpack('<6I', cpu.mem_read(cpu.reg_read(UC_ARM_REG_SP), 24))]
            if fmt == '%13s%11s%11s%11s%11s%7s%7s\n':
                body = fmt % tuple(self.string(value) for value in args)
            else:
                assert fmt == '%12s:%11lu%11lu%11lu%11lu%7lu%7lu\n', fmt
                body = fmt.replace('lu', 'd') % (self.string(args[0]), *args[1:])
            raw = body.encode()
            assert len(raw) < b
            cpu.mem_write(a, raw + b'\0')
            result = len(raw)
        else:
            return
        cpu.reg_write(UC_ARM_REG_R0, result)
        cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))

    def read(self, capacity):
        for register, value in ((UC_ARM_REG_R0, self.file), (UC_ARM_REG_R1, self.output),
                                (UC_ARM_REG_R2, capacity), (UC_ARM_REG_SP, 0x2015e000),
                                (UC_ARM_REG_LR, self.stop | 1), (UC_ARM_REG_XPSR, 0x1000000)):
            self.cpu.reg_write(register, value)
        self.cpu.emu_start(0x0c3859a1, self.stop, count=1000000)
        assert self.cpu.reg_read(UC_ARM_REG_PC) == self.stop
        length = self.cpu.reg_read(UC_ARM_REG_R0)
        assert length <= capacity
        return bytes(self.cpu.mem_read(self.output, length))


def main():
    ap = Path(sys.argv[1]).read_bytes()
    assert hashlib.sha256(ap).hexdigest() == AP_SHA256
    def word(address):
        return struct.unpack_from('<I', ap, address - 0x0c080000)[0]
    # Startup registers "Umem" in the same heap cell used by user memalign.
    name = word(0x0c0c1290) - 0x2c080000
    assert ap[name:name + 5] == b'Umem\0'
    assert word(0x0c0c1294) == word(0x0c0f0ea4) == 0x200b0d44
    probe = Meminfo(ap)
    sample = probe.read(1024)
    expected = '%13s%11s%11s%11s%11s%7s%7s\n' % ('', 'total', 'used', 'free', 'largest', 'nused', 'nfree')
    for name, stats in probe.heaps:
        total, nfree, nused, largest, used, free = stats
        expected += '%12s:%11d%11d%11d%11d%7d%7d\n' % (name, total, used, free, largest, nused, nfree)
    assert sample == expected.encode(), sample
    assert probe.read(1024) == b''
    for size in (1, 17, 79):
        partial = Meminfo(ap)
        output = bytearray()
        while chunk := partial.read(size):
            output.extend(chunk)
            assert len(output) <= len(sample)
        assert output == sample
    print('PASS exact firmware meminfo column order, byte units, EOF and partial reads')

    if len(sys.argv) < 3:
        return

    from run_n67_cube_checks import IntakeMachine

    build = Path(sys.argv[2])
    report = json.loads((build / 'build-report.json').read_text(encoding='utf-8'))
    package = next(item for item in report['cube_intake']['packages'] if item['id'] == 'resource_monitor')
    archive = (build / package['artifact']).read_bytes()
    bundle = (build / 'assets/chaos_core.n67b').read_bytes()
    runtime = {'n67-stage1.bin': (build / 'assets/n67-stage1.bin').read_bytes()}
    machine = IntakeMachine(ap, package['module_path'])
    machine.files['/proc/meminfo'] = sample
    machine.files['/proc/cpuload'] = b'12.3%\n'
    assert machine.stage(runtime, bundle)[0] == 0
    machine.phase = 'ui'
    machine.owner(True)
    machine.cpu.mem_write(0x20002000, b'R')
    assert machine.call(machine.words(machine.driver + 12)[0], 0, 0x20002000, 1) == 1
    machine.mount(0)
    assert '6.0M/16.0M' not in machine.titles() and '内存占用' not in machine.titles()

    def request(operation, expected):
        machine.files[package[operation]] = b'1'
        assert machine.advance() == 1_000_000
        machine.tick(150)
        assert machine.advance() == 1_000_000
        assert machine.files[package['load_result']] == expected
        machine.tick(1000)

    machine.files[package['inbox']] = archive
    request('load_request', b'active\n')
    labels = [node for node in machine.nodes.values() if node['text'] == '6.0M/16.0M']
    assert len(labels) == 1 and '12.3%' in machine.titles()
    for broken in (b'Umem: 16777216 bad 10485760 4194304 10 4\n', sample + bytes(1024), None):
        if broken is None:
            del machine.files['/proc/meminfo']
        else:
            machine.files['/proc/meminfo'] = broken
        machine.tick(1000)
        assert labels[0]['text'] == '--', labels[0]
    machine.files['/proc/meminfo'] = sample
    machine.tick(1000)
    assert labels[0]['text'] == '6.0M/16.0M'
    assert not machine.handles
    saved = package['settings_directory'] + '/check'
    machine.files[saved] = b'keep'
    request('disable_request', b'disabled\n')
    assert '内存占用' not in machine.titles() and 'CPU占用' not in machine.titles()
    assert '12.3%' not in machine.titles()
    assert machine.files[saved] == b'keep'
    assert package['published'] not in machine.files and package['module_path'] not in machine.files
    machine.files[package['inbox']] = archive
    request('load_request', b'active\n')
    assert '6.0M/16.0M' in machine.titles()
    print('PASS N67 native Cube sampler: enable, bad/truncated/missing data, stop, cleanup and retransmission')


if __name__ == '__main__':
    main()
