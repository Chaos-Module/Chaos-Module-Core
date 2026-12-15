#!/usr/bin/env python3
"""Execute exact AP brightness entries; model timer/property/log services only."""
import argparse
import hashlib
from pathlib import Path
import struct
import tomllib
from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS, UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_PC, UC_ARM_REG_SP, UC_ARM_REG_LR, UC_ARM_REG_XPSR

ROOT = Path(__file__).resolve().parents[1]


def verify(target, ap):
    profile = tomllib.loads((ROOT / 'firmwares' / target / 'profile.toml').read_text())
    assert hashlib.sha256(ap).hexdigest() == profile['ap_sha256']
    symbols = {s['name']: s['address'] for s in tomllib.loads(
        (ROOT / 'firmwares' / target / 'symbols/brightness.toml').read_text())['symbol']}
    v4 = target == "p67-4.103.053"
    n67 = target.startswith('n67')
    base = 0xc080000 if n67 else 0xc0c0000
    m = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    for address in (base, base + 0x20000000):
        m.mem_map(address, (len(ap) + 4095) & ~4095)
        m.mem_write(address, ap)
    m.mem_map(0x20000000, 0x200000)
    state = symbols['brightness_state']
    writes = []
    stubs = {0xc4487e8: 0, 0xc0eb0e8: 0, 0xc366a50: 600} if n67 else {0xc278a10: 1} if v4 else {0xc2dbd2c: 1}

    def service(cpu, address, size, data):
        if address in stubs:
            writes.append(address)
            cpu.reg_write(UC_ARM_REG_R0, stubs[address])
            cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))
    m.hook_add(UC_HOOK_CODE, service)

    def call(function, value):
        m.reg_write(UC_ARM_REG_R0, value)
        m.reg_write(UC_ARM_REG_R1, 0)
        m.reg_write(UC_ARM_REG_SP, 0x200ff000)
        m.reg_write(UC_ARM_REG_LR, 0x20001001)
        m.reg_write(UC_ARM_REG_XPSR, 0x1000000)
        m.emu_start(function, 0x20001000, count=10000)
        assert m.reg_read(UC_ARM_REG_PC) == 0x20001000

    m.mem_write(state + 28, struct.pack('<i', 3))
    m.mem_write(state + 4, b'\1')
    if n67:
        m.mem_write(state + 0xec, struct.pack('<I', 4))
        m.mem_write(state + 0x118, b'\1')
    else:
        m.mem_write(state + (0x128 if v4 else 0x180), b'\1')
    for nit in (600, 1200):
        call(symbols['brightness_apply'], nit)
        assert bytes(m.mem_read(state + 16, 4)) == struct.pack('<I', nit)
        assert bytes(m.mem_read(state + 4, 1)) == b'\1'
    m.mem_write(state + 28, struct.pack('<i', -1))
    call(symbols['brightness_apply'], 600)
    assert bytes(m.mem_read(state + 16, 4)) == struct.pack('<I', 1200)
    m.mem_write(state + 28, struct.pack('<i', 3))
    if n67:
        primary = 0x200b5bd0
        m.mem_write(primary + 0xe4, struct.pack('<I', primary + 0xe0))
        m.mem_write(primary + 0xc1, b'\1')
    # Sleeping-screen branch verifies the auto setter without driving hardware.
    for enabled in (0, 1):
        call(symbols['brightness_auto_set'], enabled)
        assert bytes(m.mem_read(state + 4, 1)) == bytes([enabled])
        assert bytes(m.mem_read(state + 16, 4)) == struct.pack('<I', 1200)
    print(target + ': exact firmware brightness target/auto setters passed (hardware transition modeled)')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('target')
    parser.add_argument('ap', type=Path)
    args = parser.parse_args()
    verify(args.target, args.ap.read_bytes())
