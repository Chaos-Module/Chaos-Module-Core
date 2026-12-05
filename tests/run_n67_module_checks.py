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
        self.page_count = 5
        self.worker = None
        self.worker_context = None
        self.interval = 0
        self.errno = 0x20005000
        self.fail_module_alloc = False
        self.scan_error=False
        self.directory = b''.join(struct.pack('<B97s', kind, name) for kind, name in
            [(4,b'.'),(4,b'..'),(4,b'photos'),(8,b'notes.txt')])

    def hook(self, uc, address, size, data):
        name = self.functions.get(address)
        a,b,c,d = self.args()
        if name in ('user_memalign','memalign') and self.phase=='worker' and self.fail_module_alloc:
            return self.ret(0)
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
        if name == 'lv_obj_delete':
            removed={a}
            while True:
                children={p for p,n in self.nodes.items() if n['parent'] in removed}
                if children<=removed:break
                removed|=children
            for p in removed:self.nodes.pop(p,None)
            return self.ret(0)
        if name == 'lv_bar_set_value':
            self.nodes[a]['value']=b;return self.ret(0)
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
            path=self.string(a)
            if path=='/data':body=self.directory
            elif path=='/data/chaos/plugin':
                if self.scan_error:
                    uc.mem_write(self.errno,struct.pack('<I',5));return self.ret(0)
                prefix=path+'/'
                folders=sorted({p[len(prefix):].split('/')[0] for p in self.files if p.startswith(prefix) and '/' in p[len(prefix):]})
                body=b''.join(struct.pack('<B97s',4,name.encode()) for name in folders)
            else:raise AssertionError(path)
            self.next_fd+=1; fd=self.next_fd
            key='@directory'+str(fd);self.files[key]=body;self.handles[fd]=[key,0]
            uc.mem_write(0x20005100,struct.pack('<I',fd));return self.ret(0x20005100)
        if name == 'nuttx_closedir':
            del self.handles[self.words(a)[0]];return self.ret(0)
        if name == 'user_memalign':
            return self.ret(self.allocate('user',b,a))
        if name == 'user_free':
            self.freed.append(a);del self.allocations[a];return self.ret(0)
        if name == 'mpu_alloc' and len(self.regions)==8: return self.ret(255)
        if name == 'mpu_config' and self.phase=='worker':
            assert self.cpu.reg_read(UC_ARM_REG_PRIMASK)==1, 'module MPU transaction was not protected'
        if name in ('cache_publish','mpu_alloc','mpu_config','mpu_release'):
            # These entries are already modeled under the stage's canonical names.
            if name == 'cache_publish': self.cache.append(a);return self.ret(0)
        return super().hook(uc,address,size,data)

    def click(self,p):
        self.phase='ui'
        return super().click(p)

    def mount(self,ident):
        self.phase='ui'
        return super().mount(ident)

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
        self.cpu.emu_start(pc|1,self.stop,count=getattr(self,"worker_instruction_budget",10_000_000))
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

    def settle(self):
        for _ in range(20):
            if self.advance()==50_000:self.tick(150)
            else:return
        raise AssertionError('worker/UI exchange timed out')

    def pause(self,ident):
        self.phase='ui'
        self.call(self.words(self.pages[ident]+88)[0],self.pages[ident])

    def management(self):
        self.phase='ui'
        before=set(self.nodes)
        self.mount(3)
        tools=[self.nodes[p] for p in set(self.nodes)-before]
        assert any(n['text']=='暂无已启用功能' for n in tools)
        assert not any(n['text']=='文件管理' for n in tools)
        assert not any(n['text'] in ('插件','插件管理','管理第三方chaos插件') for n in tools)
        self.pause(3)
        before=set(self.nodes)
        self.mount(1)
        more=[self.nodes[p] for p in set(self.nodes)-before]
        heading=next(n for n in more if n['text']=='插件管理')
        entry=self.nodes[heading['parent']]
        assert entry['size']==(324,112) and entry['style'][8]==6
        assert (heading['style'][7],heading['style'][8])==(20,14)
        subtitle=next(n for n in more if n['text']=='管理第三方chaos插件')
        assert subtitle['parent']==heading['parent']
        assert (subtitle['style'][7],subtitle['style'][8])==(20,61)
        about=next(n for n in more if n['text']=='关于')
        assert self.nodes[about['parent']]['style'][8]==126
        self.click(heading['parent'])
        assert self.navigation[-1]&65535==4
        self.pause(1)
        before=set(self.nodes)
        root=self.mount(4)
        self.settle()
        management=[self.nodes[p] for p in set(self.nodes)-before]
        title=next(n for n in management if n['text']=='插件管理')
        assert title['style'][8]==35
        return root,management

    def gallery(self):
        root,management=self.management()
        caption=next(n for n in self.nodes.values() if n['text']=='组件测试')
        card=self.nodes[caption['parent']]
        assert card['size']==(324,112) and card['style'][8]==6
        assert any(n['parent']==caption['parent'] and n['text'].startswith('v0.1.0 / ') for n in management)
        self.click(caption['parent'])
        detail_text={n['text'] for n in self.nodes.values()}
        assert '开启' in detail_text and '进入插件页面' in detail_text
        assert 'Chaos 组件测试' in detail_text
        switch=next(n['parent'] for n in self.nodes.values() if n['text']=='开启')
        track=next(n for n in self.nodes.values() if n['parent']==switch and n.get('size')==(76,46))
        assert track['style'][32]&0xffffff==0x2478f5
        entry=next(n['parent'] for n in self.nodes.values() if n['text']=='进入插件页面')
        assert self.nodes[entry]['style'][8]==240
        self.click(entry)
        required=['文字与基础卡片','基础卡片','点击测试','不可用入口','信息卡片',
            '多行信息卡片','单词换行','交互卡片','按钮与开关','主要按钮','次要按钮',
            '危险样式测试','卡片开关','开关行','普通设置行','独立开关','数值与进度','进度条','纯数值','五行文本卡片']
        assert set(required)<={n['text'] for n in self.nodes.values()}
        assert {'24px Aa','28px Aa','32px Aa','40px Aa'}<={n['text'] for n in self.nodes.values()}
        content=next(n for n in self.nodes.values() if n.get('scroll_dir')==12)
        assert content['size']==(336,400)
        disabled=next(n for n in self.nodes.values() if n['text']=='不可用入口')
        assert not self.nodes[disabled['parent']]['events']
        button=next(n for n in self.nodes.values() if n['text']=='主要按钮')['parent']
        callback=self.nodes[button]['events'][0][0]
        switch_row=next(n for n in self.nodes.values() if n['text']=='开关行')['parent']
        track=next(p for p,n in self.nodes.items() if n['parent']==switch_row and n.get('size')==(78,50))
        assert self.nodes[track]['style'][32]&0xffffff==0x3a3a3c
        toggle_card=next(n['parent'] for n in self.nodes.values() if n['text']=='卡片开关')
        small_track=next(p for p,n in self.nodes.items() if n['parent']==toggle_card and n.get('size')==(76,46))
        small_knob=next(n for n in self.nodes.values() if n['parent']==small_track)
        assert small_knob['size']==(36,36) and small_knob['style'][7]==5
        self.click(button)
        small_knob=next(n for n in self.nodes.values() if n['parent']==small_track)
        assert self.nodes[small_track]['style'][32]&0xffffff==0x2478f5
        assert small_knob['style'][7]==(-5 & 0xffffffff)
        assert self.nodes[track]['style'][32]&0xffffff==0x2478f5
        status=next(n for n in self.nodes.values() if n['text']=='点击成功')
        assert status['style'][85]==0xff2478f5
        assert any(n.get('value')==25 for n in self.nodes.values())
        assert any(n['text']=='已更新' for n in self.nodes.values())
        def in_page(pointer):
            while pointer in self.nodes:
                if pointer==root:return True
                pointer=self.nodes[pointer]['parent']
            return False
        back=next(p for p,n in self.nodes.items() if n['events'] and n.get('size')==(72,72) and in_page(p))
        self.click(back)
        self.settle()
        assert not any(n['text']=='点击成功' for n in self.nodes.values())
        # Calling the old module callback directly after close is harmless: the
        # module has forgotten all UI pointers even though its code is resident.
        self.call(callback,0x20002000)
        caption=next(n for n in self.nodes.values() if n['text']=='进入插件页面')
        self.click(caption['parent'])
        assert any(n['text']=='等待点击' for n in self.nodes.values())
        assert not any(n['text']=='点击成功' for n in self.nodes.values())
        assert root in self.nodes
        print(f"{getattr(self,'target_label','N67')} gallery: all components, scrolling, click/text/color/switch/progress, close/reopen passed.")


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
    if not any(item['id']=='example_module' for item in report['p2_probe']['modules']):
        _,management=m.management()
        assert any(n['text']=='暂无插件' for n in management)
        m.pause(4)
        print('Default N67 Core: management entry under Core More, no Demo required.')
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
        if ident=='example_module':m.gallery()
        count=len(m.allocations);regions=set(m.regions)
        nonce+=1;m.request(nonce,'enable',ident,'already_active')
        m.files['/data/notes.txt']=b'user data'
        nonce+=1;m.request(nonce,'disable',ident,'disabled')
        if ident=='example_module':
            assert not any(n['text']=='等待点击' for n in m.nodes.values())
            assert not any(n['text']=='组件测试' for n in m.nodes.values())
        assert inbox.removesuffix('.incoming') not in m.files
        assert m.files['/data/notes.txt']==b'user data'
        assert len(m.allocations)==count and m.regions==regions
        nonce+=1;m.request(nonce,'enable',ident,'delivery_required')
        m.files[inbox]=image
        nonce+=1;m.request(nonce,'enable',ident,'active')
        assert len(m.allocations)==count and m.regions==regions
    nonce+=1;m.request(nonce,'status','*','statuses')
    # A failed first load must not leak input/resident memory, descriptors or
    # MPU slots; a later valid delivery must still succeed without reboot.
    for failure in ('allocation','regions','configuration'):
        refused=ModuleMachine(ap)
        assert refused.stage(resources,bundle)[0]==0
        refused.phase='ui';refused.cpu.mem_write(0x20003000,b'R')
        assert refused.call(refused.words(refused.driver+12)[0],0,0x20003000,1)==1
        refused.advance()
        baseline=dict(refused.allocations);regions=set(refused.regions)
        module=next(x for x in report['p2_probe']['modules'] if x['id']=='file_management')
        image=(args.probe/module['artifact']).read_bytes()
        if failure=='allocation':refused.fail_module_alloc=True
        elif failure=='regions':refused.regions=set(range(8))
        else:refused.variant='mpu_failure'
        refused.files[module['inbox']]=image
        refused.request(1,'enable','file_management','load_failed')
        assert refused.allocations==baseline
        assert refused.regions==(set(range(8)) if failure=='regions' else regions)
        assert refused.cpu.reg_read(UC_ARM_REG_PRIMASK)==0
        refused.fail_module_alloc=False;refused.regions=regions;refused.variant=None
        refused.files[module['inbox']]=image
        refused.request(2,'enable','file_management','active')
    print('N67 failed allocation, MPU exhaustion/configuration rollback and later retry passed.')
    print('N67 compiled Core + independent modules: delivery, SHA refusal, activation, directory, stop, redelivery passed.')
    print('Scheduler/VFS/MPU/cache/GUI are modeled; physical-device verification remains pending.')


if __name__=='__main__':main()
