#!/usr/bin/env python3
"""Execute compiled P67 callback wrappers. Lifecycle, VFS and UI leaves modeled.
The exact AP supplies native table bytes and transition context initialization.
"""
import argparse,hashlib,shutil,struct,subprocess,tomllib
from pathlib import Path
from elftools.elf.elffile import ELFFile
from unicorn import Uc,UC_ARCH_ARM,UC_MODE_THUMB,UC_MODE_MCLASS,UC_HOOK_CODE
from unicorn.arm_const import *
ROOT=Path(__file__).resolve().parents[1]

def main():
 p=argparse.ArgumentParser(description=__doc__);p.add_argument('ap',type=Path);p.add_argument('core',type=Path);a=p.parse_args()
 ap=a.ap.read_bytes();profile=tomllib.loads((ROOT/'firmwares/p67-3.101.043/profile.toml').read_text())
 assert hashlib.sha256(ap).hexdigest()==profile['ap_sha256']
 out=ROOT/'build/transition-probe.elf'
 linker=shutil.which('ld.lld')
 if not linker:p.error('ld.lld is required to link the ARM probe')
 subprocess.run([linker,'-Ttext=0x1d000000','-Tdata=0x3d100000','-Tbss=0x3d200000','-e','chaos_core_init','-o',str(out),str(a.core)],check=True)
 m=Uc(UC_ARCH_ARM,UC_MODE_THUMB|UC_MODE_MCLASS)
 m.mem_map(0x10000,0x1000);m.mem_map(0x20000000,0x400000);m.mem_map(0x1c000000,0x2000000);m.mem_map(0x3c000000,0x2000000)
 for base in (0xc0c0000,0x2c0c0000):m.mem_map(base,(len(ap)+4095)&~4095);m.mem_write(base,ap)
 with out.open('rb') as stream:
  elf=ELFFile(stream)
  for seg in elf.iter_segments():
   if seg['p_type']=='PT_LOAD':m.mem_write(seg['p_vaddr'],seg.data())
  symbols={s.name:s['st_value'] for s in elf.get_section_by_name('.symtab').iter_symbols()}
 configure=next(v for k,v in symbols.items() if 'p67_transitions9configure' in k)
 owner,registry,table,node,app,proxy=7,0x200eb640,0x3c004000,0x3c005000,0x3c006000,0x3c007000
 stop,handler,lookup=0x20001000,0xc0c1000,0xc0c1100
 def word(p,v):m.mem_write(p,struct.pack('<I',v))
 def read(p):return struct.unpack('<I',m.mem_read(p,4))[0]
 word(0x200eb688,0x2cde7d18);word(registry,0x20005800);word(0x20005804,node);word(node+4,0x20005800);m.mem_write(node+0x10,struct.pack('<H',300))
 word(registry+0x18,table);word(table+0x4c,lookup|1);word(app+4,proxy);m.mem_write(app+0x16,struct.pack('<H',300))
 stocks=[0xc547699,0xc547765,0xc5475f9,0xc54751d];offsets=[0x4c,0x50,0x5c,0x64]
 for offset,stock in zip(offsets,stocks):word(app+offset,stock)
 calls={s:0 for s in stocks};shows=[];timers=[];captured=[]
 def service(cpu,address,size,data):
  if address==stop:cpu.emu_stop();return
  result=None
  if address in (0xca45c6c,0xca45db0):
   sp=cpu.reg_read(UC_ARM_REG_SP)
   captured.append((address,[cpu.reg_read(r) for r in (UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2,UC_ARM_REG_R3)],
                    struct.unpack('<6I',m.mem_read(sp,24))))
   result=0
  elif address==handler:result=0
  elif address==0x1c02f868:result=0
  elif address==lookup:assert cpu.reg_read(UC_ARM_REG_R0)==300;result=app
  elif address==0xc587ed0:timers.append(cpu.reg_read(UC_ARM_REG_R0));result=0x20008000
  elif address in [s&~1 for s in stocks]:
   assert cpu.reg_read(UC_ARM_REG_R0)==app
   stock=address|1;calls[stock]+=1;result=0x1234 if stock==stocks[0] else 0
  elif address==0xca6cc98:
   shows.append(tuple(cpu.reg_read(r) for r in [UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2,UC_ARM_REG_R3]));result=91
  elif address==0xcac0c40:
   dest=cpu.reg_read(UC_ARM_REG_R0);n=cpu.reg_read(UC_ARM_REG_R2);m.mem_write(dest,bytes(n));result=dest
  elif address==0xc201fe0:
   dest=cpu.reg_read(UC_ARM_REG_R1);m.mem_write(dest,struct.pack('<qi',1,0));result=0
  if result is not None:
   cpu.reg_write(UC_ARM_REG_R0,result);cpu.reg_write(UC_ARM_REG_PC,cpu.reg_read(UC_ARM_REG_LR))
 m.hook_add(UC_HOOK_CODE,service)
 def call(f,*args):
  for r,v in zip([UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2,UC_ARM_REG_R3],[*args,0,0,0,0]):m.reg_write(r,v)
  m.reg_write(UC_ARM_REG_SP,0x201ff000);m.reg_write(UC_ARM_REG_LR,stop|1);m.reg_write(UC_ARM_REG_XPSR,0x1000000)
  m.emu_start(f,stop,count=100000);assert m.reg_read(UC_ARM_REG_PC)==stop,'callback recursion or instruction budget exceeded'
  return m.reg_read(UC_ARM_REG_R0)
 assert call(configure,owner,handler|1)==0;assert len(timers)==1
 hook=read(read(0x200eb688)+24)
 # Unknown/deep-link data must retain the original synchronous show arguments.
 deep=0x20009000;word(deep,0xdeadbeef)
 for _ in range(50):
  assert call(hook,300,9,deep,0)==91
  wrappers=[read(app+o) for o in offsets];assert wrappers!=stocks
  assert call(wrappers[0],app,22,33)==0x1234
  for wrapper in wrappers[1:]:call(wrapper,app)
  # Native destroy leaves the descriptor registered. Repeat with that same
  # object, exactly where the previous implementation recorded itself.
  assert wrappers==[read(app+o) for o in offsets]
 assert all(v==50 for v in calls.values()),calls
 assert len(shows)==50 and all(row==(300,9,deep,0) for row in shows)
 assert call(configure,owner,0)==0
 assert [read(app+o) for o in offsets]==stocks
 assert read(0x200eb688)==0x2cde7d18
 assert call(configure,owner,handler|1)==0 and len(timers)==1
 # A foreign table must survive disabling our owner.
 foreign=0x2000a000;word(0x200eb688,foreign)
 assert call(configure,owner,0)==0 and read(0x200eb688)==foreign
 # Keep third-party edits to individual entries of our copied table too.
 word(0x200eb688,0x2cde7d18)
 assert call(configure,owner,handler|1)==0
 ours=read(0x200eb688);word(ours+4,0x0c0c1201)
 assert call(configure,owner,0)==0
 assert read(0x200eb688)==ours and read(ours+4)==0x0c0c1201
 assert read(ours+24)==0x0ca6cc99
 # Native completion structures are allocated in PSRAM as well.
 objects=next(v for k,v in symbols.items() if 'p67_transitions7OBJECTS' in k)
 events=next(v for k,v in symbols.items() if 'p67_transitions6EVENTS' in k)
 done=next(v for k,v in symbols.items() if 'p67_transitions9completed' in k)
 object,animation=0x3c010000,0x3c020000
 word(objects,object);word(events,0);word(animation,object)
 call(done,animation);assert read(events)==2
 word(objects,0);word(events,0)
 # Execute exact firmware IN/OUT recipe readers, with rendering as a modeled leaf.
 ctx=0x2000b000
 call(0xca45609,ctx)
 word(ctx+36,168);word(ctx+40,240);word(ctx+44,200);word(ctx+48,0)
 call(0xca46249,0x2000c000,0x2000d001,ctx)
 call(0xca462d9,0x2000c000,0x2000d001,ctx)
 assert captured[0][1]==[0x2000c000,0,255,204]
 assert captured[1][1]==[0x2000c000,255,0,256]
 assert captured[0][2]==(256,200,0,0x2000d001,ctx+36,0)
 assert captured[1][2]==(204,200,0,0x2000d001,ctx+36,0)
 print('Exact firmware IN/OUT recipes: alpha/scale, duration, pivot and completion callback ABI passed (renderer leaf modeled).')
 print('Compiled ARM hooks: 50 create/foreground/hide/destroy cycles, deep-link arguments, re-enable, single timer, safe table restoration passed. UI/GPU leaves modeled.')
if __name__=='__main__':main()
