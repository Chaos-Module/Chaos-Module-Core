#!/usr/bin/env python3
"""Verify exact AP configured timeout and its separation from session leases."""
import argparse
import hashlib
from pathlib import Path
import struct
import tomllib
from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS
from unicorn.arm_const import UC_ARM_REG_R0, UC_ARM_REG_SP, UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_XPSR
ROOT=Path(__file__).resolve().parents[1]


def verify(target, ap):
    profile=tomllib.loads((ROOT/'firmwares'/target/'profile.toml').read_text())
    assert hashlib.sha256(ap).hexdigest()==profile['ap_sha256']
    symbol=tomllib.loads((ROOT/'firmwares'/target/'symbols/screen_timeout.toml').read_text())['symbol'][0]
    n67=target.startswith('n67')
    xip=0xc080000 if n67 else 0xc0c0000
    screen=0x200b5bd0 if n67 else 0x2013f368
    assert symbol['address']==screen+0xd4
    m=Uc(UC_ARCH_ARM, UC_MODE_THUMB|UC_MODE_MCLASS)
    for address in (xip,xip+0x20000000):
        m.mem_map(address,(len(ap)+4095)&~4095); m.mem_write(address,ap)
    m.mem_map(0x20000000,0x200000)
    def write(address,value):m.mem_write(address,struct.pack('<I',value))
    def word(address):return struct.unpack('<I',m.mem_read(address,4))[0]
    def call(address):
        m.reg_write(UC_ARM_REG_SP,0x200ff000);m.reg_write(UC_ARM_REG_LR,0x20001001)
        m.reg_write(UC_ARM_REG_XPSR,0x1000000)
        m.emu_start(address|1,0x20001000,count=1000)
        assert m.reg_read(UC_ARM_REG_PC)==0x20001000
    sentinel=screen+0xe0
    # No sessions: original refresh reads +D4, compares with effective +1B8.
    for ms in (1000,5000,15000,2147483000):
        write(screen+0xd4,ms);write(screen+0x1b8,ms);write(screen+0xe4,sentinel)
        call(0xc44bae0 if n67 else 0xca70360)
        assert word(symbol['address'])==ms
        if not n67:
            call(0xca722dc);assert m.reg_read(UC_ARM_REG_R0)==ms
    # A temporary session can extend the effective deadline independently.
    session=0x20002000
    write(session+4,sentinel);write(session+12,600000)
    write(screen+0xe4,session);write(screen+0xd4,5000);write(screen+0x1b8,600000)
    call(0xc44bae0 if n67 else 0xca70360)
    assert word(symbol['address'])==5000 and word(screen+0x1b8)==600000
    print(target+': configured timeout remains distinct from temporary session lease (exact AP)')


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('target');p.add_argument('ap',type=Path)
    args=p.parse_args();verify(args.target,args.ap.read_bytes())
