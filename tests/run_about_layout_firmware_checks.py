#!/usr/bin/env python3
"""Recover original About relative-flow calls from exact AP instructions.

Text/translation/style/layout leaves are explicit models. This proves native
anchor slots, ordering, gaps and the five-argument alignment call convention.
"""
import argparse,hashlib,struct,tomllib
from pathlib import Path
from unicorn import Uc,UC_ARCH_ARM,UC_MODE_THUMB,UC_MODE_MCLASS,UC_HOOK_CODE
from unicorn.arm_const import *
ROOT=Path(__file__).resolve().parents[1]

def verify(target,ap):
    if target == "p67-4.103.053":
        from run_p67_v4_about import verify as verify_v4
        return verify_v4(ap)
    n67=target.startswith('n67');base=0xc080000 if n67 else 0xc0c0000
    assert hashlib.sha256(ap).hexdigest()==tomllib.loads((ROOT/'firmwares'/target/'profile.toml').read_text())['ap_sha256']
    m=Uc(UC_ARCH_ARM,UC_MODE_THUMB|UC_MODE_MCLASS)
    for address in (base,base+0x20000000):
        m.mem_map(address,(len(ap)+4095)&~4095);m.mem_write(address,ap)
    m.mem_map(0x20000000,0x200000)
    slots=0x200cd088 if n67 else 0x20111c20
    groups=(0x14,0x1c,0x24,0x30,0x40) if n67 else (0x14,0x2c,0x24,0x1c,0x44)
    object=lambda offset:0x20010000+offset*256
    offsets=[0xc,0x10]+[offset for title in groups for offset in (title,title+4)]
    if n67:offsets.append(0x48)
    for offset in offsets:m.mem_write(slots+offset,struct.pack('<I',object(offset)))
    aligned=[];entry=0xc23c8b8 if n67 else 0xc588ef0
    stubs=[0xc263e08,0xc0e45e0,0xc23ba44,0xc241158,0xc441ff2] if n67 else [0xc588a70,0xc589490,0xc1e5c38,0xc4bf898,0xc588960,0xc5883f0]
    def hook(cpu,address,size,data):
        if address==entry:
            args=tuple(cpu.reg_read(r) for r in (UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2,UC_ARM_REG_R3))
            gap=struct.unpack('<i',cpu.mem_read(cpu.reg_read(UC_ARM_REG_SP),4))[0]
            aligned.append((*args,gap))
        elif address not in stubs:return
        cpu.reg_write(UC_ARM_REG_R0,0);cpu.reg_write(UC_ARM_REG_PC,cpu.reg_read(UC_ARM_REG_LR))
    for address in stubs+[entry]:m.hook_add(UC_HOOK_CODE,hook,begin=address,end=address)
    m.reg_write(UC_ARM_REG_SP,0x201ff000);m.reg_write(UC_ARM_REG_R7,0x201ff008)
    m.reg_write(UC_ARM_REG_R4,slots);m.reg_write(UC_ARM_REG_R8,0x20080000)
    m.reg_write(UC_ARM_REG_R6,5)
    start,end=(0xc2cfdae,0xc2cfefe) if n67 else (0xc54d2d4,0xc54d4b0)
    m.emu_start(start|1,end,count=10000);assert m.reg_read(UC_ARM_REG_PC)==end
    align,group_gap,value_gap=(13,15,5) if n67 else (14,20,0)
    expected=[];previous=0xc
    for offset in offsets[1:]:
        footer=n67 and offset==0x48
        gap=group_gap if offset in groups or footer else value_gap
        expected.append((object(offset),object(previous),14 if footer else align,0,gap));previous=offset
    assert aligned==expected,(aligned,expected)
    print(target+': original About slot order, relative alignment and inter-field gaps passed; text/style/layout leaves modeled')

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('target');p.add_argument('ap',type=Path)
    a=p.parse_args();verify(a.target,a.ap.read_bytes())
