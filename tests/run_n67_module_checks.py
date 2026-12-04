#!/usr/bin/env python3
"""Execute staged N67 Core + independent modules; firmware scheduling/GUI/MPU are models."""
import argparse
import hashlib
import json
import struct
import tomllib
from pathlib import Path
from run_n67_core_checks import Machine, ROOT
from toolchain.n67_loader import build_bundle, build_runtime
from unicorn.arm_const import *


class ModuleMachine(Machine):
    def __init__(self, ap):
        super().__init__(ap)
        for item in tomllib.loads((ROOT/'firmwares/n67-3.1.190/symbols/modules.toml').read_text())['symbol']:
            self.functions.setdefault(item['address']&~1,item['name'])
        self.worker = None
        self.worker_context = None
        self.interval = 0
        self.errno = 0x20005000
        self.directory = b''.join(struct.pack('<B97s', kind, name) for kind, name in
            [(4,b'.'),(4,b'..'),(4,b'photos'),(8,b'notes.txt')])

    def hook(self, uc, address, size, data):
        name = self.functions.get(address)
        a,b,c,d = self.args()
        if name == 'nuttx_pthread_attr_init':
            uc.mem_write(a,bytes(12)); return self.ret(0)
        if name == 'nuttx_pthread_attr_setstacksize':
            assert b == 16384; uc.mem_write(a+8,struct.pack('<I',b)); return self.ret(0)
        if name == 'nuttx_pthread_create':
            assert self.words(b+8)[0] == 16384
            self.worker = (c,d); uc.mem_write(a,struct.pack('<I',5)); return self.ret(0)
        if name == 'nuttx_usleep':
            assert self.phase == 'worker' and a in (50_000,1_000_000)
            self.interval=a; self.ret(0); uc.emu_stop(); return
        if name == 'nuttx_errno_location': return self.ret(self.errno)
        if name == 'nuttx_rename':
            source,target = self.string(a),self.string(b)
            if source not in self.files: return self.ret(-1)
            self.files[target]=self.files.pop(source); return self.ret(0)
        if name == 'nuttx_unlink':
            path=self.string(a)
            if path not in self.files:
                uc.mem_write(self.errno,struct.pack('<I',2)); return self.ret(-1)
            del self.files[path]; return self.ret(0)
        if name == 'nuttx_opendir':
            assert self.string(a)=='/data'
            self.next_fd+=1; fd=self.next_fd
            self.files['@directory']=self.directory;self.handles[fd]=['@directory',0]
            uc.mem_write(0x20005100,struct.pack('<I',fd));return self.ret(0x20005100)
        if name == 'nuttx_closedir':
            del self.handles[self.words(a)[0]];return self.ret(0)
        if name == 'user_memalign':
            return self.ret(self.allocate('user',b,a))
        if name == 'user_free':
            self.freed.append(a);del self.allocations[a];return self.ret(0)
        if name == 'mpu_alloc' and len(self.regions)==8: return self.ret(255)
        if name in ('cache_publish','mpu_alloc','mpu_config','mpu_release'):
            # These entries are already modeled under the stage's canonical names.
            if name == 'cache_publish': self.cache.append(a);return self.ret(0)
        return super().hook(uc,address,size,data)

    def tick(self, period):
        self.phase='ui'
        for timer,(callback,ms,_) in list(self.timers.items()):
            if ms == period: self.call(callback,timer)

    def advance(self):
        self.phase='worker'
        if self.worker_context is None:
            callback,context=self.worker
            self.cpu.reg_write(UC_ARM_REG_R0,context)
            self.cpu.reg_write(UC_ARM_REG_SP,0x2014e000)
            self.cpu.reg_write(UC_ARM_REG_LR,self.stop|1)
            self.cpu.reg_write(UC_ARM_REG_XPSR,0x1000000)
            pc=callback
        else:
            self.cpu.context_restore(self.worker_context)
            pc=self.cpu.reg_read(UC_ARM_REG_PC)
        self.interval=0
        self.cpu.emu_start(pc|1,self.stop,count=10_000_000)
        assert self.interval, 'worker did not yield'
        self.worker_context=self.cpu.context_save()
        assert not self.handles
        return self.interval

    def request(self, nonce, action, module, expected):
        token=f'{nonce:016x}'
        self.files['/data/chaos/p2.request']=f'{token} {action} {module}\n'.encode()
        for _ in range(20):
            if self.advance()==50_000:self.tick(150)
            else:break
        else:raise AssertionError('request timed out')
        result=self.files['/data/chaos/p2.result'].decode()
        assert result.splitlines()[0]==f'{token} {module} {expected}', result
        return result


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ap',type=Path)
    parser.add_argument('probe',type=Path)
    args=parser.parse_args()
    ap=args.ap.read_bytes()
    assert hashlib.sha256(ap).hexdigest()=='3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f'
    report=json.loads((args.probe/'build-report.json').read_text())
    assert report['target_id']=='n67-3.1.190'
    resources,_=build_runtime(ROOT/'build/n67-3.1.190/loader')
    bundle,_=build_bundle((args.probe/'chaos_core.elf').read_bytes(),'chaos_n67_load')
    m=ModuleMachine(ap)
    assert m.stage(resources,bundle)[0]==0
    assert m.gui_calls==0
    m.phase='ui';m.cpu.mem_write(0x20003000,b'R')
    assert m.call(m.words(m.driver+12)[0],0,0x20003000,1)==1
    assert m.worker
    m.advance()
    assert b'n67-3.1.190' in m.files['/data/chaos/p2.catalog']
    nonce=0
    for module in report['p2_probe']['modules']:
        image=(args.probe/module['artifact']).read_bytes()
        assert hashlib.sha256(image).hexdigest()==module['sha256']
        assert len(image)==module['size_bytes']
        inbox=module['inbox'];ident=module['id']
        nonce+=1;m.request(nonce,'enable',ident,'delivery_required')
        m.files[inbox]=image[:-1]+bytes([image[-1]^1])
        nonce+=1;m.request(nonce,'enable',ident,'unverified')
        m.files[inbox]=image
        nonce+=1;result=m.request(nonce,'enable',ident,'active')
        if ident=='file_management':assert '/data\nphotos/\nnotes.txt' in result
        count=len(m.allocations);regions=set(m.regions)
        nonce+=1;m.request(nonce,'enable',ident,'already_active')
        m.files['/data/notes.txt']=b'user data'
        nonce+=1;m.request(nonce,'disable',ident,'disabled')
        assert inbox.removesuffix('.incoming') not in m.files
        assert m.files['/data/notes.txt']==b'user data'
        assert len(m.allocations)==count and m.regions==regions
        nonce+=1;m.request(nonce,'enable',ident,'delivery_required')
        m.files[inbox]=image
        nonce+=1;m.request(nonce,'enable',ident,'active')
        assert len(m.allocations)==count and m.regions==regions
    nonce+=1;m.request(nonce,'status','*','statuses')
    print('N67 compiled Core + independent modules: delivery, SHA refusal, activation, directory, stop, redelivery passed.')
    print('Scheduler/VFS/MPU/cache/GUI are modeled; physical-device verification remains pending.')


if __name__=='__main__':main()
