#!/usr/bin/env python3
"""Execute original RTC ioctl dispatcher; model RTC driver, locks and clock sync."""
import argparse,hashlib,struct,tomllib
from pathlib import Path
from unicorn import Uc,UC_ARCH_ARM,UC_MODE_THUMB,UC_MODE_MCLASS,UC_HOOK_CODE
from unicorn.arm_const import *
ROOT=Path(__file__).resolve().parents[1]
def verify(target,ap):
    profile=tomllib.loads((ROOT/'firmwares'/target/'profile.toml').read_text());assert hashlib.sha256(ap).hexdigest()==profile['ap_sha256']
    v4=target=="p67-4.103.053"
    n67=target.startswith('n67');base=0xc080000 if n67 else 0xc0c0000
    m=Uc(UC_ARCH_ARM,UC_MODE_THUMB|UC_MODE_MCLASS)
    if v4:m.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M33)
    for address in (base,base+0x20000000):m.mem_map(address,(len(ap)+4095)&~4095);m.mem_write(address,ap)
    m.mem_map(0x20000000,0x200000)
    stop,fd,inode,device,lower,ops,buffer=0x20001000,0x20002000,0x20003000,0x20004000,0x20005000,0x20006000,0x20007000
    m.mem_write(fd+16,struct.pack('<I',inode));m.mem_write(inode+(32 if v4 else 28 if n67 else 24),struct.pack('<I',device))
    m.mem_write(device,struct.pack('<I',lower));m.mem_write(lower,struct.pack('<I',ops));m.mem_write(ops+4,struct.pack('<I',0x20008001))
    calls=[];status=0
    stubs={0xc0e9dfc:0,0xc0e9e8c:0,0xc4db9ac:0} if n67 else {0xc1e693c:0,0xc1e697c:0,0xc201dac:0}
    if v4:
        # Run the uncontended mutex paths with a real current-task slot.
        m.mem_write(0x200b8060,struct.pack('<I',0x20009000))
        m.mem_write(0x20009034,struct.pack('<I',17))
        m.mem_write(device+4,struct.pack('<I',0x7fffffff))
        stubs={0xca61630:0,0xc9ef2d8:0,0xca61c8c:0,0xca52dec:0}
    def hook(cpu,address,size,data):
        if address==stop:cpu.emu_stop();return
        if address in stubs or address==0x20008000:
            if v4 and address==0xca61c8c:
                cpu.mem_write(cpu.reg_read(UC_ARM_REG_R0),struct.pack('<qi',123,700000000))
            calls.append((address,cpu.reg_read(UC_ARM_REG_R0),cpu.reg_read(UC_ARM_REG_R1)))
            cpu.reg_write(UC_ARM_REG_R0,status if address==0x20008000 else stubs[address]);cpu.reg_write(UC_ARM_REG_PC,cpu.reg_read(UC_ARM_REG_LR))
    m.hook_add(UC_HOOK_CODE,hook)
    # N67 prologue recovered by the dispatcher entry before its file+16 lookup.
    entry=0xc9fe190 if v4 else 0xc0c80bc if n67 else 0xc1ae8c8
    for status in ([0,1,0xfffffffb] if v4 else [0,0xfffffffb]):
        calls.clear();m.reg_write(UC_ARM_REG_SP,0x201ff000);m.reg_write(UC_ARM_REG_LR,stop|1)
        for reg,value in zip((UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2),(fd,0x1902,buffer)):m.reg_write(reg,value)
        m.emu_start(entry|1,stop,count=10000)
        assert m.reg_read(UC_ARM_REG_PC)==stop
        driver=[c for c in calls if c[0]==0x20008000];assert driver==[(0x20008000,lower,buffer)],driver
        sync=0xca61630 if v4 else 0xc4db9ac if n67 else 0xc201dac
        assert any(c[0]==sync for c in calls)==(status==0)
        assert m.reg_read(UC_ARM_REG_R0)==status
    if v4:
        def call(address,first,second):
            m.reg_write(UC_ARM_REG_SP,0x201ff000)
            m.reg_write(UC_ARM_REG_LR,stop|1)
            m.reg_write(UC_ARM_REG_R0,first)
            m.reg_write(UC_ARM_REG_R1,second)
            m.emu_start(address|1,stop,count=100000)
            assert m.reg_read(UC_ARM_REG_PC)==stop,hex(m.reg_read(UC_ARM_REG_PC))
            return m.reg_read(UC_ARM_REG_R0)
        m.mem_write(0x201348e8,struct.pack('<qi',1700000000,400000000))
        m.mem_write(0x201348d8,struct.pack('<qi',30,100000000))
        for clock,expected in ((1,(1700000124,100000000)),(2,(153,800000000))):
            assert call(0xca61a5c,clock,buffer)==0
            assert struct.unpack('<qi',m.mem_read(buffer,12))==expected
        # Model a ready state with zero UTC offset. The converters run in ROM.
        m.mem_write(0x201329dc,b'\2\2')
        epoch=buffer+64
        m.mem_write(epoch,struct.pack('<q',1709164800))
        for converter in (0xca53124,0xca52f8c):
            m.mem_write(buffer,b'\xa5'*48)
            assert call(converter,epoch,buffer)==buffer
            assert struct.unpack('<8i',m.mem_read(buffer,32))==(0,0,0,29,1,124,4,59)
            assert m.mem_read(buffer+44,4)==b'\xa5'*4
    print(target+': original RTC set dispatch, pointer ABI, success clock sync and failure propagation passed')
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('target');p.add_argument('ap',type=Path);a=p.parse_args();verify(a.target,a.ap.read_bytes())
