#!/usr/bin/env python3
"""Execute original exact-AP scroll getters and absolute axis setters."""
import argparse,hashlib,struct,tomllib
from pathlib import Path
from unicorn import Uc,UC_ARCH_ARM,UC_MODE_THUMB,UC_MODE_MCLASS,UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2,UC_ARM_REG_R3,UC_ARM_REG_SP,UC_ARM_REG_LR,UC_ARM_REG_PC
ROOT=Path(__file__).resolve().parents[1]

def verify(ap,target):
    profile=tomllib.loads((ROOT/'firmwares'/target/'profile.toml').read_text(encoding='utf-8'))
    assert hashlib.sha256(ap).hexdigest()==profile['ap_sha256']
    n67=target.startswith('n67')
    getter,setter=(0xc23bcc9,0xc2426b5) if n67 else (0x1c02cce9,0x1c02dfed)
    get_y=0xc23bd03 if n67 else 0x1c02ccfd
    set_y=0xc242ca1 if n67 else 0x1c02e1a1
    v4=target=="p67-4.103.053"
    if v4:
        getter,get_y,setter,set_y=0x1c02d431,0x1c02d445,0x1c02eaf1,0x1c02eca5
    for current,requested in [(0,176),(93,176),(176,50),(176,176),(0,0),(93,1200)]:
        m=Uc(UC_ARCH_ARM,UC_MODE_THUMB|UC_MODE_MCLASS)
        m.mem_map(0xc080000,0x1000000);m.mem_write(0xc080000,ap)
        if not n67:
            m.mem_map(0x1c000000,0x100000);m.mem_write(0x1c000000,ap[0x542ac:0xdbcec] if v4 else ap[0x4d440:0xcd940])
        m.mem_map(0x20000000,0x20000)
        obj,attrs,stop=0x20001000,0x20002000,0x20003000
        m.mem_write(obj+8,struct.pack('<I',attrs))
        attr_x = attrs + (16 if n67 else 36 if v4 else 32)
        attr_y = attrs + (18 if n67 else 40 if v4 else 36)
        coordinate = '<h' if n67 else '<i'
        m.mem_write(attr_x,struct.pack(coordinate,-current))
        vertical = 31 - current
        m.mem_write(attr_y,struct.pack(coordinate,-vertical))
        lower={};calls=[]
        cancel=0xc258710 if n67 else 0x1c05e258 if v4 else 0x1c059dd0
        by=0xc2425d8 if n67 else 0x1c02de40 if v4 else 0x1c02d708
        lower[cancel]=lambda a,b,c,d:0
        if v4:
            lower.update({0x1c02cdb4:lambda *a:0,0x1c081a80:lambda *a:0,
                          0x1c02d17c:lambda *a:500,0x1c02d46c:lambda *a:500})
        elif not n67:
            lower.update({0x1c02c760:lambda *a:0,0x1c07aad8:lambda *a:0,
                          0x1c02c93c:lambda *a:500,0x1c02cd24:lambda *a:500})
        lower[by]=lambda a,b,c,d:0
        def hook(cpu,address,size,data):
            if address==stop:cpu.emu_stop();return
            if address in lower:
                args=tuple(cpu.reg_read(r) for r in [UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2,UC_ARM_REG_R3])
                calls.append((address,args));cpu.reg_write(UC_ARM_REG_R0,lower[address](*args));cpu.reg_write(UC_ARM_REG_PC,cpu.reg_read(UC_ARM_REG_LR))
        m.hook_add(UC_HOOK_CODE,hook)
        def call(address,*args):
            m.reg_write(UC_ARM_REG_SP,0x2001f000);m.reg_write(UC_ARM_REG_LR,stop|1)
            for register,value in zip([UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2,UC_ARM_REG_R3],args):m.reg_write(register,value)
            m.emu_start(address,stop,count=100000)
            assert m.reg_read(UC_ARM_REG_PC)==stop
            return m.reg_read(UC_ARM_REG_R0)
        assert call(getter,obj)==current
        assert call(get_y,obj)==vertical & 0xffffffff
        # The horizontal setter expects the no-overscroll fixture below.
        m.mem_write(attr_y,struct.pack(coordinate,0))
        call(setter,obj,requested,0)
        assert calls[0][0]==cancel and calls[0][1][0]==obj
        movements=[args for address,args in calls if address==by]
        if n67 or current!=requested:
            delta=current-requested
            if not n67:delta=max(-500,delta) # lower content-extent fixture 500.
            assert movements==[(obj,delta&0xffffffff,0,0)],movements
        else:assert not movements
        calls.clear()
        m.mem_write(attr_x,struct.pack(coordinate,0))
        m.mem_write(attr_y,struct.pack(coordinate,-current))
        call(set_y,obj,requested,0)
        assert calls[0][0]==cancel and calls[0][1][0]==obj
        movements=[args for address,args in calls if address==by]
        delta=current-requested
        if not n67:
            delta=max(-500,delta)
        expected=[(obj,0,delta&0xffffffff,0)] if n67 or delta else []
        assert movements==expected,movements
        m.mem_write(obj+8,bytes(4));assert call(getter,obj)==0;assert call(get_y,obj)==0
        if n67 and current==0 and requested==0:
            guard = 0x200bf396
            m.mem_map(0x200bf000,0x1000)
            calls.clear()
            lower[0xc2406cc]=lambda *a:attrs
            lower[0xc23c808]=lambda *a:0
            m.mem_write(attrs+0x22,b'\x02')
            call(0xc23c881,obj)
            assert [(addr,args[0]) for addr,args in calls]==[(0xc2406cc,obj),(0xc23c808,attrs)]
            assert m.mem_read(attrs+0x22,1)==m.mem_read(guard,1)==b'\x00'
            m.mem_write(guard,b'\x01')
            calls.clear()
            call(0xc23c881,obj)
            assert not calls
    print(target+': original AP signed X/Y getters and absolute setters passed')

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('ap',type=Path);p.add_argument('target');a=p.parse_args();verify(a.ap.read_bytes(),a.target)
