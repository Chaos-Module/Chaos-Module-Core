#!/usr/bin/env python3
"""Real P67 stock loader/Core/demo instructions with modeled native GUI services."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import tomllib
from unicorn import UC_HOOK_CODE
from run_p67_core_probe_checks import CoreProbe, ROOT, SCRATCH
from run_n67_core_checks import Machine
from run_n67_module_checks import ModuleMachine


class Gallery(CoreProbe):
    def __init__(self,ap):
        super().__init__(ap,{},b'')
        self.install_gui_model()

    def install_gui_model(self):
        self.target_label="P67"
        self.nodes={};self.pages={};self.nextnode=0x30800000;self.navigation=[]
        self.cpu.mem_map(0x1c000000,0x100000)
        symbols={}
        for path in (ROOT/'firmwares/p67-3.101.043/symbols').glob('*.toml'):
            for item in tomllib.loads(path.read_text()).get('symbol',[]):symbols[item['name']]=item
        for name,item in symbols.items():
            if item['isa']!='thumb' or not (name.startswith(('lv_','lvx_','activity_page_')) or name == 'home_style_set') or name in ('lv_timer_create','lv_timer_del'):
                continue
            address=item['address']&~1
            if address in self.services:continue
            # run_service takes register count from signature; use an exact
            # four-argument closure rather than leaking the capture parameter.
            def bind(label):return lambda a,b,c,d:self.gui(label,a,b,c,d)
            self.services[address]=bind(name)
            self.cpu.hook_add(UC_HOOK_CODE,self.run_service,begin=address,end=address)

    def advance(self):
        self.ui_phase=False
        return super().advance()

    def create_timer(self,callback,period,context):
        if period!=1000:return super().create_timer(callback,period,context)
        assert self.ui_phase and context==0
        handle=self.alloc(4)
        self.timers[handle]=(callback,period)
        return handle

    def pause(self,ident):
        self.ui_phase=True
        self.call(self.words(self.pages[ident]+92)[0],self.pages[ident])

    settle=ModuleMachine.settle
    management=ModuleMachine.management
    node=Machine.node
    def words(self,p,n=1):return struct.unpack('<'+'I'*n,self.cpu.mem_read(p,4*n))
    def string(self,p):return self.name(p,1024).decode() if p else ''
    def install_app(self,descriptor,pages,count):
        super().install_app(descriptor,pages,count)
        for p in self.words(pages,count):
            ident,owner=struct.unpack('<HH',self.cpu.mem_read(p+20,4))
            assert owner==self.app[0];self.pages[ident]=p
        return 0
    def gui(self,name,a,b,c,d):
        assert self.ui_phase, name
        if name in ('lv_obj_create','lvx_label_create','lv_image_create','lv_bar_create','lvx_page_content_create'):
            return self.node(name,a)
        if name in ('lvx_object_delete','lv_obj_delete'):
            removed={a}
            while True:
                children={p for p,n in self.nodes.items() if n['parent'] in removed}
                if children<=removed:break
                removed|=children
            for p in removed:self.nodes.pop(p,None)
        elif name=='lv_obj_remove_style_all':self.nodes[a]['style'].clear()
        elif name=='lvx_label_set_text':self.nodes[a]['text']=self.string(b)
        elif name=='lv_image_set_src':self.nodes[a]['source']=self.string(b)
        elif name=='lvx_object_set_size':self.nodes[a]['size']=(b,c)
        # Geometry keys 7/8/9 are normalized across the GUI models. Native
        # 043 X is property 8. Keep direct style writes in the same coordinates.
        elif name=='lvx_object_align':self.nodes[a]['style'].update({9:b,7:c,8:d})
        elif name=='home_style_set':
            self.nodes[a]['style'][7 if (b,d)==(8,0) else b]=c
        elif name in ('lvx_object_add_flag','lv_obj_add_flag'):self.nodes[a]['flags']|=b
        elif name=='lv_obj_clear_flag':self.nodes[a]['flags']&=~b
        elif name=='lv_obj_set_style_text_color':self.nodes[a]['style'][85]=b|0xff000000
        elif name=='lv_obj_set_style_bg_color':self.nodes[a]['style'][32]=b|0xff000000
        elif name=='lv_obj_set_style_bg_opa':self.nodes[a]['style'][33]=b
        elif name=='lv_obj_set_style_text_opa':self.nodes[a]['style'][86]=b
        elif name=='lv_obj_set_style_radius':self.nodes[a]['style'][11]=b
        elif name=='lvx_style_apply':self.nodes[a]['style'][87]=b
        elif name=='lv_obj_add_event_cb':
            self.nodes[a]['events'].append((b,c,d))
            if c in (19,25):return a  # non-null HIT_TEST and DRAW subscriptions
        elif name=='lv_obj_get_scroll_x':return self.nodes[a].get('scroll_x',0)
        elif name=='lv_obj_get_scroll_y':return self.nodes[a].get('scroll_y',0)
        elif name=='lv_obj_scroll_to_x':
            assert c==0
            self.nodes[a]['scroll_x']=b
        elif name=='lv_obj_scroll_to_y':
            assert c==0
            self.nodes[a]['scroll_y']=b
        elif name=='lv_obj_set_scroll_dir':self.nodes[a]['scroll_dir']=b
        elif name in ('lv_obj_set_scrollbar_mode','lv_bar_set_range'):pass
        elif name=='lv_bar_set_value':self.nodes[a]['value']=b
        elif name=='lv_event_get_code':return self.words(a+8)[0]
        elif name=='activity_page_back':self.navigation.append('back')
        elif name=='activity_page_goto':self.navigation.append(a)
        else:raise AssertionError('unexpected GUI service '+name)
        return 0
    def mount(self,ident):
        self.ui_phase=True
        page=self.pages[ident];root=self.node('root')
        self.call(self.words(page+76)[0],page,root,0)
        self.call(self.words(page+80)[0],page)
        return root
    def click(self,p):
        self.ui_phase=True
        event=SCRATCH+0x800
        self.cpu.mem_write(event,struct.pack('<III',p,p,7)+bytes(16))
        callback=next(callback for callback,code,_ in self.nodes[p]['events'] if code==7)
        return self.call(callback,event)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ap',type=Path);parser.add_argument('probe',type=Path)
    args=parser.parse_args();ap=args.ap.read_bytes()
    assert hashlib.sha256(ap).hexdigest()=='519307675665e4866d722a8119a98589c397b614ac3294cb87bfc86de45756ec'
    report=json.loads((args.probe/'build-report.json').read_text())
    entry=next((m for m in report['p2_probe']['modules'] if m['id']=='example_module'),None)
    m=Gallery(ap);m.boot((args.probe/'chaos_core.ko').read_bytes())
    if entry is None:
        _,management=m.management()
        assert any(n['text']=='暂无插件' for n in management)
        print('Default P67 Core: management entry under Core More, no Demo required; GUI is modeled.')
        return
    payload=(args.probe/entry['artifact']).read_bytes()
    assert hashlib.sha256(payload).hexdigest()==entry['sha256']
    m.files[entry['inbox'].encode()]=payload
    m.expect_result(1,b'enable',b'example_module',b'active',b'Chaos UI component gallery')
    ModuleMachine.gallery(m)
    m.expect_result(2,b'disable',b'example_module',b'disabled')
    assert not any(n['text'] in ('组件测试','等待点击') for n in m.nodes.values())
    m.files[entry['inbox'].encode()]=payload
    m.expect_result(3,b'enable',b'example_module',b'active',b'Chaos UI component gallery')
    ModuleMachine.gallery(m)
    print('P67 real loader + compiled demo: component gallery, interactions, close, stop and fresh redelivery passed; GUI is modeled.')


if __name__=='__main__':main()
