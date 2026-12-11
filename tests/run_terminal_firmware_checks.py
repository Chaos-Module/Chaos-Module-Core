#!/usr/bin/env python3
"""Execute exact AP console constructors, PTY controls and foreground lease calls."""
import argparse,hashlib,struct,tomllib
from pathlib import Path
from unicorn import Uc,UC_ARCH_ARM,UC_MODE_THUMB,UC_MODE_MCLASS,UC_HOOK_CODE
from unicorn.arm_const import *
ROOT=Path(__file__).resolve().parents[1]
def verify(target,ap):
 n67=target.startswith('n67');base=0xc080000 if n67 else 0xc0c0000
 assert hashlib.sha256(ap).hexdigest()==tomllib.loads((ROOT/'firmwares'/target/'profile.toml').read_text())['ap_sha256']
 m=Uc(UC_ARCH_ARM,UC_MODE_THUMB|UC_MODE_MCLASS)
 for addr in (base,base+0x20000000):m.mem_map(addr,(len(ap)+4095)&~4095);m.mem_write(addr,ap)
 m.mem_map(0x20000000,0x200000)
 stop,console=0x20001000,0x20002000
 stubs={};calls=[]
 def hook(cpu,address,size,data):
  if address==stop:cpu.emu_stop();return
  if address in stubs:
   args=tuple(cpu.reg_read(r) for r in [UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2,UC_ARM_REG_R3]);calls.append((address,args))
   value=stubs[address](*args);cpu.reg_write(UC_ARM_REG_R0,value&0xffffffff);cpu.reg_write(UC_ARM_REG_PC,cpu.reg_read(UC_ARM_REG_LR))
 m.hook_add(UC_HOOK_CODE,hook)
 def call(addr,*args):
  m.reg_write(UC_ARM_REG_SP,0x201ff000);m.reg_write(UC_ARM_REG_LR,stop|1)
  for reg,val in zip([UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2,UC_ARM_REG_R3],args):m.reg_write(reg,val)
  m.emu_start(addr|1,stop,count=100000);assert m.reg_read(UC_ARM_REG_PC)==stop
  return m.reg_read(UC_ARM_REG_R0)
 stubs[0xc0f112c if n67 else 0xc1f90bc]=lambda size,*_:console if size==(0x568 if n67 else 0x5b8) else 0
 assert call(0xc100578 if n67 else 0xc238e28,1)==console
 readword=lambda p:struct.unpack('<I',m.mem_read(p,4))[0]
 assert readword(console+(0x460 if n67 else 0x4b0))==1
 assert readword(console+(0x464 if n67 else 0x4b4))==2
 assert m.mem_read(console+(0x45c if n67 else 0x4a8),1)==b'\1'
 assert readword(console+(0x28 if n67 else 0x2c))&1
 assert readword(console+16)&1
 # Real PTY ioctl fields differ between targets. Never use a shared layout.
 fd,inode,endpoint,shared,arg=0x20004000,0x20005000,0x20006000,0x20007000,0x20008000
 m.mem_write(fd+16,struct.pack('<I',inode));m.mem_write(inode+(28 if n67 else 24),struct.pack('<I',endpoint));m.mem_write(endpoint,struct.pack('<I',shared))
 number,locked=(0xb3,0xb1) if n67 else (0xe3,0xe1)
 m.mem_write(shared+number,b'\7');m.mem_write(shared+locked,b'\1')
 stubs.update({a:lambda *args:0 for a in ([0xc0e9dfc,0xc0e9e8c,0xc0bcaf8,0xc37a398] if n67 else [0xc1e693c,0xc1e697c,0xc206864,0xc1cff88])})
 entry=0xc0c90a4 if n67 else 0xc1ac2e0
 assert call(entry,fd,0x12b,arg)==0 and readword(arg)==7
 # Unlock N67's exact value argument. P67 semaphore entry is recovered by hook below.
 if n67:
  assert call(entry,fd,0x12c,0)==0 and m.mem_read(shared+locked,1)==b'\0'
  assert call(entry,fd,0x118,29)==0xffffffe7 # -ENOTTY; adaptation is necessary.
  # Execute stock NSH's claim/wait/release segment, proving adapter callback ABI.
  events=[];waited=[]
  m.mem_write(console+16,struct.pack('<I',0x20009001))
  m.mem_write(console+0x45c,b'\1')
  stubs[0x20009000]=lambda obj,req,pid,_:events.append((obj,req,pid)) or 0
  stubs[0xc0bdb90]=lambda pid,status,options,_:waited.append((pid,options)) or pid
  m.reg_write(UC_ARM_REG_SP,0x201ff000);m.reg_write(UC_ARM_REG_R7,0x201fe000);m.reg_write(UC_ARM_REG_R4,console);m.reg_write(UC_ARM_REG_R10,29);m.reg_write(UC_ARM_REG_R6,1)
  m.emu_start(0xc100fd9,0xc10102e,count=1000)
  assert events==[(console,0x118,29),(console,0x119,0)] and waited==[(29,4)],(events,waited)
  # Parent relationship guard in original waitpid: TCB+8 -> group+8 parent.
  parent,pg,child,cg=0x20010000,0x20011000,0x20012000,0x20013000
  m.mem_write(parent+8,struct.pack('<I',pg));m.mem_write(pg+4,struct.pack('<I',17));m.mem_write(child+8,struct.pack('<I',cg));m.mem_write(cg+8,struct.pack('<I',17))
  stubs[0xc0bab74]=lambda *args:child
  m.reg_write(UC_ARM_REG_R9,parent);m.reg_write(UC_ARM_REG_R4,29)
  m.emu_start(0xc0bda71,0xc0bda88,count=1000);assert m.reg_read(UC_ARM_REG_PC)==0xc0bda88
 else:
  # Original initialization for the smaller terminal font. Prove this style
  # by actual instructions rather than assuming adjacent globals are sizes.
  stubs[0xc589398]=lambda *_:0
  stubs[0xc4b7fbc]=lambda family,size,style,_:0x20018000
  stubs[0xc587b38]=lambda *_:0
  first=len(calls)
  m.emu_start(0xc4c1435,0xc4c144c,count=1000)
  created=calls[first:];assert len(created)==3
  assert created[0][0]==0xc589398 and created[0][1][0]==0x2010cec8
  assert [(a,args[:3]) for a,args in created[1:]]==[
   (0xc4b7fbc,(1,20,0)),(0xc587b38,(0x2010cec8,0x20018000,0))]
 print(target+': exact console/PTY, native foreground and font contracts passed; allocation, locks and wait leaves modeled')
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('target');p.add_argument('ap',type=Path);a=p.parse_args();verify(a.target,a.ap.read_bytes())
