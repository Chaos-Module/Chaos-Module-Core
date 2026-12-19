#!/usr/bin/env python3
"""Verify exact AP configured timeout and its separation from session leases."""
import argparse
import hashlib
from pathlib import Path
import struct
import tomllib
from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS, UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3, UC_ARM_REG_SP, UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_XPSR
ROOT=Path(__file__).resolve().parents[1]


def verify(target, ap):
    profile=tomllib.loads((ROOT/'firmwares'/target/'profile.toml').read_text())
    assert hashlib.sha256(ap).hexdigest()==profile['ap_sha256']
    symbol=tomllib.loads((ROOT/'firmwares'/target/'symbols/screen_timeout.toml').read_text())['symbol'][0]
    n67=target.startswith('n67')
    xip=0xc080000 if n67 else 0xc0c0000
    v4=target=="p67-4.103.053"
    link, effective = (0xe8, 0x1c8) if v4 else (0xe4, 0x1b8)
    refresh = 0xc44bae0 if n67 else 0xc8d6de0 if v4 else 0xca70360
    screen=0x200b5bd0 if n67 else 0x20117810 if v4 else 0x2013f368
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
    sentinel=screen+link-(0 if v4 else 4)
    # No sessions: original refresh reads +D4, compares with effective +1B8.
    for ms in (1000,5000,15000,2147483000):
        write(screen+0xd4,ms);write(screen+effective,ms);write(screen+link,sentinel)
        call(refresh)
        assert word(symbol['address'])==ms
        if not n67:
            call(0xc8d8c0c if v4 else 0xca722dc);assert m.reg_read(UC_ARM_REG_R0)==ms
    # A temporary session can extend the effective deadline independently.
    session=0x20002000
    write(session+(0 if v4 else 4),sentinel);write(session+12,600000)
    write(screen+link,session);write(screen+0xd4,5000);write(screen+effective,600000)
    call(refresh)
    assert word(symbol['address'])==5000 and word(screen+effective)==600000
    symbols={s['name']:s['address'] for s in tomllib.loads(
        (ROOT/'firmwares'/target/'symbols/screen_timeout.toml').read_text())['symbol']}
    properties=[]
    def string(pointer):return bytes(m.mem_read(pointer,80)).split(b'\0')[0]
    def service(cpu,address,size,data):
        a,b,c,d=(cpu.reg_read(r) for r in (UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2,UC_ARM_REG_R3))
        if address==(0xc4487e8 if n67 else 0xc281b38 if v4 else 0xc2e4a98):
            key,value=(string(a),b) if n67 else (string(b),int(string(c)))
            assert key==b'persist.screen.dimmer_timeout'
            properties.append(value)
        elif not n67 and address==(0xca46938 if v4 else 0xc1ea8bc):
            assert b==32
            cpu.mem_write(a,str(d).encode()+b'\0')
        else:return
        cpu.reg_write(UC_ARM_REG_R0,0);cpu.reg_write(UC_ARM_REG_PC,cpu.reg_read(UC_ARM_REG_LR))
    m.hook_add(UC_HOOK_CODE,service)
    write(screen+link,sentinel)
    for value in (1000,30000,2147483000):
        # Keep the effective value equal to avoid modeling timer hardware;
        # the original setter and refresh still execute against configured RAM.
        write(screen+effective,value)
        m.reg_write(UC_ARM_REG_R0,value);call(symbols['screen_dimmer_timeout_set'])
        assert word(symbol['address'])==value and properties[-1]==value
        count=len(properties)
        m.reg_write(UC_ARM_REG_R0,value);call(symbols['screen_dimmer_timeout_set'])
        assert len(properties)==count
    if v4:
        write(screen+effective,5000)
        m.reg_write(UC_ARM_REG_R0,0);call(symbols['screen_dimmer_timeout_set'])
        assert properties[-1]==5000 and word(symbol['address'])==5000
        count=len(properties)
    for value in ((0x80000000,0xffffffff) if v4 else (0,0x80000000,0xffffffff)):
        m.reg_write(UC_ARM_REG_R0,value);call(symbols['screen_dimmer_timeout_set'])
        assert word(symbol['address'])==(5000 if v4 else 2147483000) and len(properties)==count
    if target == "p67-3.101.043":
        # Exercise the actual UI-thread session API. Model allocator, logs,
        # unrelated brightness/gesture policies and the sleeping screen only.
        allocations = [0x20003000, 0x20004000]
        freed = []
        def service_session(cpu, address, size, user):
            if address == 0xc1f8fcc:
                assert cpu.reg_read(UC_ARM_REG_R0) == 1 and cpu.reg_read(UC_ARM_REG_R1) == 32
                cpu.reg_write(UC_ARM_REG_R0, allocations.pop(0) if allocations else 0)
            elif address == 0xc1f8ff8:
                freed.append(cpu.reg_read(UC_ARM_REG_R0))
            elif address not in (0xc1f0d20, 0xca70e0c, 0xca701c0, 0xca714b4):
                return
            cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))
        m.hook_add(UC_HOOK_CODE,service_session)
        def invoke(name, handle, mode=0):
            m.reg_write(UC_ARM_REG_R0,handle)
            m.reg_write(UC_ARM_REG_R1,mode)
            call(symbols['screen_session_'+name])
            return m.reg_read(UC_ARM_REG_R0)
        for pos in (screen+0xd8,screen+0xe0):
            write(pos,pos)
            write(pos+4,pos)
        write(screen+0xd4,5000)
        write(screen+effective,5000)
        def held():
            return m.mem_read(screen+0x1ac,1)[0]
        handles = []
        for _ in range(2):
            handle = invoke('create',0x20001080)
            assert handle and word(handle+8)==0x20001080
            invoke('set_keepon',handle,1)
            invoke('start',handle,0)
            assert held()==1 and m.mem_read(handle+0x1c,2)==bytes([0,1])
            handles.append(handle)
        assert invoke('create',0x20001080)==0
        invoke('destroy',handles[0])
        assert held()==1
        invoke('destroy',handles[1])
        assert held()==0 and freed==handles
        assert word(screen+0xd4)==word(screen+effective)==5000 and len(properties)==count
        for pos in (screen+0xd8,screen+0xe0):
            assert word(pos)==word(pos+4)==pos
        print('keep-on session, independent owner, allocation failure and release passed')
    print(target+': exact AP timeout setter/property, unchanged/invalid refusal and temporary lease separation passed')


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('target');p.add_argument('ap',type=Path)
    args=p.parse_args();verify(args.target,args.ap.read_bytes())
