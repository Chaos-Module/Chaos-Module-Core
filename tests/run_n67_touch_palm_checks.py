#!/usr/bin/env python3
"""Execute exact N67 palm setter/refresh; property, logging and IPC are modeled."""
import argparse
import hashlib
from pathlib import Path
import struct
import tomllib
from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS, UC_HOOK_CODE
from unicorn.arm_const import (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2,
                              UC_ARM_REG_SP, UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_XPSR)

ROOT = Path(__file__).resolve().parents[1]
STATE = 0x200B5BD0


def verify(ap):
    profile = tomllib.loads((ROOT/'firmwares/n67-3.1.190/profile.toml').read_text())
    assert hashlib.sha256(ap).hexdigest() == profile['ap_sha256']
    symbols = {s['name']: s['address'] for s in tomllib.loads(
        (ROOT/'firmwares/n67-3.1.190/symbols/native.toml').read_text())['symbol']}
    assert symbols['screen_touch_palm'] == STATE + 0xD2
    m = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    for base in (0x0C080000, 0x2C080000):
        m.mem_map(base, (len(ap)+4095) & ~4095)
        m.mem_write(base, ap)
    m.mem_map(0x20000000, 0x200000)
    persisted, notifications = {}, []

    def byte(at): return m.mem_read(STATE+at, 1)[0]
    def word(at, value): m.mem_write(at, struct.pack('<I', value))
    def service(cpu, address, size, data):
        if address not in (0x0C4487E8, 0x0C0EB0E8, 0x0C43466C, 0x0C37E1B4):
            return
        a, b = cpu.reg_read(UC_ARM_REG_R0), cpu.reg_read(UC_ARM_REG_R1)
        if address == 0x0C4487E8:
            key = bytes(cpu.mem_read(a, 64)).split(b'\0')[0]
            assert key == b'persist.screen.touch_palm'
            persisted[key] = b
        elif address == 0x0C43466C:
            notifications.append((a, b))
        elif address == 0x0C37E1B4:
            assert b == 0x906
            # This IPC byte combines wake flags, never palm rejection.
            pointer = cpu.reg_read(UC_ARM_REG_R2)
            assert cpu.mem_read(pointer, 1)[0] == bool(byte(0x328) or byte(0x329))
        cpu.reg_write(UC_ARM_REG_R0, 0)
        cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))
    m.hook_add(UC_HOOK_CODE, service)

    def call(address, value):
        m.reg_write(UC_ARM_REG_R0, value)
        m.reg_write(UC_ARM_REG_SP, 0x200FF000)
        m.reg_write(UC_ARM_REG_LR, 0x20001001)
        m.reg_write(UC_ARM_REG_XPSR, 0x1000000)
        m.emu_start(address | 1, 0x20001000, count=10000)
        assert m.reg_read(UC_ARM_REG_PC) == 0x20001000

    word(STATE+0xE4, STATE+0xE0)  # empty session list
    word(STATE+0x45C, 4)  # exercise native wake IPC publication
    for double_click, slide_up in ((0, 0), (0, 1), (1, 0), (1, 1)):
        m.mem_write(STATE+0xD0, bytes([double_click, slide_up, 1]))
        for enabled in (0, 1, 0):
            call(symbols['screen_touch_palm_set'], enabled)
            call(symbols['screen_touch_palm_refresh'], 1)
            assert byte(0xD2) == byte(0x1B6) == enabled
            assert byte(0xD0) == byte(0x328) == double_click
            assert byte(0xD1) == byte(0x329) == slide_up
            assert persisted[b'persist.screen.touch_palm'] == enabled
            # Older Core corrupted only effective double-click. An unchanged
            # native setter plus explicit refresh repairs it from user config.
            m.mem_write(STATE+0x328, bytes([1-double_click]))
            call(symbols['screen_touch_palm_set'], enabled)
            call(symbols['screen_touch_palm_refresh'], 1)
            # Repeated firmware policy refresh (including charging) retains it.
            for _ in range(3): call(symbols['screen_touch_palm_refresh'], 1)
            assert byte(0xD2) == byte(0x1B6) == enabled
            assert byte(0x328) == double_click and byte(0x329) == slide_up
    assert all(a == 0x14 and b in (2, 3) for a, b in notifications)
    # Session policy may temporarily override effective palm without changing
    # the user's configured value or the persisted setting.
    session = 0x20002000
    word(STATE+0xE4, session); word(session+4, STATE+0xE0)
    call(symbols['screen_touch_palm_set'], 1)
    m.mem_write(session+0x11, b'\x02')
    call(symbols['screen_touch_palm_refresh'], 1)
    assert byte(0xD2) == 1 and byte(0x1B6) == 0
    word(STATE+0xE4, STATE+0xE0)
    call(symbols['screen_touch_palm_refresh'], 1)
    assert byte(0xD2) == byte(0x1B6) == 1
    print('N67 exact AP: configured palm, persist key, wake flags, repeated refresh, legacy repair and session override passed')
    print('Property storage/IPC/touch hardware modeled; physical sleep/wake/charging remains a device check.')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ap', type=Path)
    verify(parser.parse_args().ap.read_bytes())
