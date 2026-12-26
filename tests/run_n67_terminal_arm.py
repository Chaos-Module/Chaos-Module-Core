"""Run the real ARM queue, spawn and PTY adapters with simulated NuttX services."""
from pathlib import Path
import struct
import subprocess
import tempfile
import tomllib
from elftools.elf.elffile import ELFFile
from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS, UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_R0, UC_ARM_REG_SP, UC_ARM_REG_PC, UC_ARM_REG_LR

ROOT = Path(__file__).resolve().parents[1]
STOP, BUF = 0x20000000, 0x20001000
cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
cpu.mem_map(0x10000, 0x200000)
cpu.mem_map(STOP, 0x40000)
cpu.mem_map(0x0c080000, 0x800000)
with tempfile.TemporaryDirectory() as temp:
    output = Path(temp)/'pty.elf'
    subprocess.run(['rustc','--edition=2021','--target','thumbv8m.main-none-eabi',
                    '--cfg','chaos_lvgl8','-Copt-level=s','-Cpanic=abort',
                    '-Clink-arg=-Ttext=0x100000','-Clink-arg=-ecommand',
                    'tests/n67_terminal_arm.rs','-o',output],cwd=ROOT,check=True)
    with output.open('rb') as stream:
        elf=ELFFile(stream)
        entry=elf.header['e_entry']
        for seg in elf.iter_segments():
            if seg['p_type']=='PT_LOAD':
                cpu.mem_write(seg['p_vaddr'],seg.data())
services={}
for path in (ROOT/'firmwares/n67-3.1.190/symbols').glob('*.toml'):
    for s in tomllib.loads(path.read_text()).get('symbol',[]):
        services[s['address'] & ~1]=s['name']

def words(p,n=1):
    return struct.unpack('<'+'I'*n,cpu.mem_read(p,4*n))

worker_pc=worker_context=None
worker_attempts=shell_attempts=reaps=0
running=eof=False
fds=set()
tx=bytearray()
rx=bytearray()

def service(u,address,size,data):
    global worker_pc,worker_attempts,shell_attempts,reaps
    name=services[address]
    a,b,c,d=[u.reg_read(UC_ARM_REG_R0+i) for i in range(4)]
    result=0
    if name=='terminal_attr_init':
        u.mem_write(a,bytes(20))
    elif name=='terminal_task_spawn':
        task=bytes(u.mem_read(a,20)).split(b'\0')[0]
        assert bytes(u.mem_read(d,2))==b'\x04\x64'
        assert words(u.reg_read(UC_ARM_REG_SP),2)==(0,0)
        if not running:
            assert task==b'chaos.terminal' and c==0 and not fds
            assert words(d+8)==(16384,)
            worker_attempts+=1
            worker_pc=b
            result=-12 if worker_attempts==1 else 93
        else:
            assert task==b'chaos.nsh' and words(d+8)==(32768,)
            node,=words(c)
            for expected in [(2,81,0),(2,81,1),(2,81,2),(1,80,0),(1,81,0)]:
                node,kind,old,new=words(node,4)
                assert (kind,old,new)==expected
            assert node==0 and fds=={80,81}
            shell_attempts+=1
            result=-12 if shell_attempts==1 else 42
    else:
        assert running, 'UI touched terminal IO: '+name
        if name=='nuttx_open':
            path=bytes(u.mem_read(a,16)).split(b'\0')[0]
            result={b'/dev/ptmx':80,b'/dev/pts/7':81}[path]
            assert result not in fds
            fds.add(result)
        elif name=='nuttx_ioctl':
            assert a==80 and b in (0x12b,0x12c,0x30a)
            if b==0x12b:u.mem_write(c,struct.pack('<I',7))
        elif name=='nuttx_close':
            fds.remove(a)
        elif name=='nuttx_read':
            assert fds=={80} and a==80
            result=min(c,len(rx)) if rx else (0 if eof else -11)
            if result>0:
                u.mem_write(b,bytes(rx[:result]))
                del rx[:result]
        elif name=='nuttx_write':
            assert fds=={80} and a==80
            result=min(c,2)
            tx.extend(u.mem_read(b,result))
        elif name=='terminal_waitpid':
            assert a==42 and eof
            reaps+=1
            result=a
        elif name=='nuttx_usleep':
            assert a==20000
        else:raise AssertionError(name)
    u.reg_write(UC_ARM_REG_R0,result & 0xffffffff)
    u.reg_write(UC_ARM_REG_PC,u.reg_read(UC_ARM_REG_LR))
    if name=='nuttx_usleep':u.emu_stop()

cpu.hook_add(UC_HOOK_CODE,service,begin=0x0c080000,end=0x0c87ffff)
def invoke(op,owner=17,payload=b''):
    if payload:cpu.mem_write(BUF,payload)
    for i,arg in enumerate((op,owner,BUF,len(payload) or 512)):
        cpu.reg_write(UC_ARM_REG_R0+i,arg)
    cpu.reg_write(UC_ARM_REG_SP,STOP+0x20000)
    cpu.reg_write(UC_ARM_REG_LR,STOP|1)
    cpu.emu_start(entry,STOP,count=100000)
    assert cpu.reg_read(UC_ARM_REG_PC)==STOP
    result=cpu.reg_read(UC_ARM_REG_R0)
    if op==2 and 0<result<=512:return bytes(cpu.mem_read(BUF,result))
    return result if result<2**31 else result-2**32

def step():
    global running,worker_context
    running=True
    if worker_context:
        cpu.context_restore(worker_context)
        pc=cpu.reg_read(UC_ARM_REG_PC)
    else:
        pc=worker_pc
        cpu.reg_write(UC_ARM_REG_SP,STOP+0x30000)
        cpu.reg_write(UC_ARM_REG_LR,STOP|1)
    cpu.emu_start(pc|1,STOP,count=100000)
    worker_context=cpu.context_save()
    running=False

assert invoke(0)==-5 and invoke(0,18)==0
assert invoke(0,18)==-16 and invoke(0)==-16
step()
assert b'errno=12' in invoke(2,18) and not fds and invoke(3,18)==0
for cycle in range(10):
    eof=False
    tx.clear()
    rx.extend(b'NSH ready\n')
    assert invoke(0)==0 and invoke(0)==-16
    step()
    assert invoke(2)==b'[NSH started]\nNSH ready\n'
    assert invoke(1,payload=b'abc\n')==0
    step();step()
    assert tx==b'abc\n'
    assert invoke(3)==-16
    step();step();step()
    assert tx==b'abc\nexit\n'
    eof=True
    step()
    assert not fds and invoke(3)==0
assert worker_attempts==2 and shell_attempts==11 and reaps==10
print('N67 ARM: worker and shell failure recovery, busy rejection, 10 PTY cycles, partial writes and EOF cleanup passed')
