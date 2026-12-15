#!/usr/bin/env python3
"""Original AP display rotation writes; model refresh/Lua leaves explicitly."""
import argparse,hashlib,struct,tomllib
from pathlib import Path
from unicorn import Uc,UC_ARCH_ARM,UC_MODE_THUMB,UC_MODE_MCLASS,UC_HOOK_CODE
from unicorn.arm_const import *
ROOT=Path(__file__).resolve().parents[1]
def verify(target,ap):
 profile=tomllib.loads((ROOT/'firmwares'/target/'profile.toml').read_text());assert hashlib.sha256(ap).hexdigest()==profile['ap_sha256']
 v4=target == "p67-4.103.053"
 n67=target.startswith('n67');base=0xc080000 if n67 else 0xc0c0000
 m=Uc(UC_ARCH_ARM,UC_MODE_THUMB|UC_MODE_MCLASS)
 for address in (base,base+0x20000000):m.mem_map(address,(len(ap)+4095)&~4095);m.mem_write(address,ap)
 if not n67:m.mem_map(0x1c000000,0x100000);m.mem_write(0x1c000000,ap[0x542ac:0xdbcec] if v4 else ap[0x4d440:0xcd940])
 m.mem_map(0x20000000,0x200000)
 stop,disp,drv,userdata=0x20001000,0x20002000,0x20003000,0x20004000
 m.mem_write(disp,struct.pack('<I',drv));m.mem_write(drv,struct.pack('<hh',336,480));m.mem_write(userdata,struct.pack('<I',disp))
 if n67:m.mem_write(0x200b3750,struct.pack('<I',disp))
 rotation=0;calls=[]
 if n67:m.mem_write(drv+0x44,struct.pack("<I",stop+0x101))
 stubs={0xc497e24:lambda:userdata,0xc1806a4:lambda:rotation*90,0xc2578fc:lambda:336,0xc257920:lambda:480,0xc0e6740:lambda:0,0xc24090c:lambda:0} if n67 else {(0x1c02ff88 if v4 else 0x1c02f3e4):lambda:0}
 def hook(cpu,address,size,data):
  if address==stop:cpu.emu_stop();return
  if n67 and address==stop+0x100:
   assert cpu.reg_read(UC_ARM_REG_R0)==drv
   calls.append(address);cpu.reg_write(UC_ARM_REG_PC,cpu.reg_read(UC_ARM_REG_LR));return
  if address in stubs:
   calls.append(address);cpu.reg_write(UC_ARM_REG_R0,stubs[address]());cpu.reg_write(UC_ARM_REG_PC,cpu.reg_read(UC_ARM_REG_LR))
 m.hook_add(UC_HOOK_CODE,hook)
 for rotation in (2,0):
  m.reg_write(UC_ARM_REG_SP,0x201ff000);m.reg_write(UC_ARM_REG_LR,stop|1);m.reg_write(UC_ARM_REG_R0,userdata if n67 else disp);m.reg_write(UC_ARM_REG_R1,rotation)
  m.emu_start(0xc46c721 if n67 else 0x1c031049 if v4 else 0x1c03046d,stop,count=20000);assert m.reg_read(UC_ARM_REG_PC)==stop
  flags=m.mem_read(drv+16 if n67 else disp+(0x2f8 if v4 else 0x2f4),1)[0]
  assert (flags>>(4 if n67 else 1))&3==rotation
  if n67:assert calls.count(stop+0x100)==(1 if rotation==2 else 2)
 print(target+': original display rotation 0/180 native field and refresh ABI passed (refresh/Lua leaves modeled)')
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('target');p.add_argument('ap',type=Path);a=p.parse_args();verify(a.target,a.ap.read_bytes())
