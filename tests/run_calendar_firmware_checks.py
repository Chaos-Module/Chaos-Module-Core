#!/usr/bin/env python3
"""Execute original RTC ioctl dispatcher; model RTC driver, locks and clock sync."""
import argparse,hashlib,struct,tomllib
from pathlib import Path
from unicorn import Uc,UC_ARCH_ARM,UC_MODE_THUMB,UC_MODE_MCLASS,UC_HOOK_CODE
from unicorn.arm_const import *
ROOT=Path(__file__).resolve().parents[1]
def verify(target,ap):
    profile=tomllib.loads((ROOT/'firmwares'/target/'profile.toml').read_text());assert hashlib.sha256(ap).hexdigest()==profile['ap_sha256']
    n67=target.startswith('n67');base=0xc080000 if n67 else 0xc0c0000
    m=Uc(UC_ARCH_ARM,UC_MODE_THUMB|UC_MODE_MCLASS)
    for address in (base,base+0x20000000):m.mem_map(address,(len(ap)+4095)&~4095);m.mem_write(address,ap)
    m.mem_map(0x20000000,0x200000)
    stop,fd,inode,device,lower,ops,buffer=0x20001000,0x20002000,0x20003000,0x20004000,0x20005000,0x20006000,0x20007000
    m.mem_write(fd+16,struct.pack('<I',inode));m.mem_write(inode+(28 if n67 else 24),struct.pack('<I',device))
    m.mem_write(device,struct.pack('<I',lower));m.mem_write(lower,struct.pack('<I',ops));m.mem_write(ops+4,struct.pack('<I',0x20008001))
    calls=[];status=0
    stubs={0xc0e9dfc:0,0xc0e9e8c:0,0xc4db9ac:0} if n67 else {0xc1e693c:0,0xc1e697c:0,0xc201dac:0}
    def hook(cpu,address,size,data):
        if address==stop:cpu.emu_stop();return
        if address in stubs or address==0x20008000:
            calls.append((address,cpu.reg_read(UC_ARM_REG_R0),cpu.reg_read(UC_ARM_REG_R1)))
            cpu.reg_write(UC_ARM_REG_R0,status if address==0x20008000 else stubs[address]);cpu.reg_write(UC_ARM_REG_PC,cpu.reg_read(UC_ARM_REG_LR))
    m.hook_add(UC_HOOK_CODE,hook)
    # N67 prologue recovered by the dispatcher entry before its file+16 lookup.
    entry=0xc0c80bc if n67 else 0xc1ae8c8
    for status in (0,(-5)&0xffffffff):
        calls.clear();m.reg_write(UC_ARM_REG_SP,0x201ff000);m.reg_write(UC_ARM_REG_LR,stop|1)
        for reg,value in zip((UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2),(fd,0x1902,buffer)):m.reg_write(reg,value)
        m.emu_start(entry|1,stop,count=10000)
        assert m.reg_read(UC_ARM_REG_PC)==stop
        driver=[c for c in calls if c[0]==0x20008000];assert driver==[(0x20008000,lower,buffer)],driver
        sync=0xc4db9ac if n67 else 0xc201dac
        assert any(c[0]==sync for c in calls)==(status==0)
        assert m.reg_read(UC_ARM_REG_R0)==status
    print(target+': original RTC set dispatch, pointer ABI, success clock sync and failure propagation passed')
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('target');p.add_argument('ap',type=Path);a=p.parse_args();verify(a.target,a.ap.read_bytes())
