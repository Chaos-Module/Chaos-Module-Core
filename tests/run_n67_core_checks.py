#!/usr/bin/env python3
"""Execute the production staged loader and Core; model firmware services only.

Requires the exact AP path and a completed n67 build. GUI rendering, cache,
MPU enforcement, VFS/allocators are explicit model boundaries, not device proof.
"""
import argparse
import hashlib
import struct
import sys
import tomllib
import zlib
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT))
from toolchain.n67_loader import build_bundle,build_runtime
from unicorn import Uc,UC_ARCH_ARM,UC_MODE_THUMB,UC_MODE_MCLASS,UC_HOOK_CODE
from unicorn.arm_const import *

class Machine:
    def __init__(self,ap,variant=None):
        self.cpu=Uc(UC_ARCH_ARM,UC_MODE_THUMB|UC_MODE_MCLASS)
        self.cpu.mem_map(0x0c080000,0x800000);self.cpu.mem_write(0x0c080000,ap)
        self.cpu.mem_map(0x2c080000,0x800000);self.cpu.mem_write(0x2c080000,ap)
        self.cpu.mem_map(0x20000000,0x200000);self.cpu.mem_map(0x3c000000,0x2000000)
        self.cpu.mem_map(0xe000e000,0x2000)
        self.stop=0x20001000;self.kernel=0x200f1000;self.user=0x3cf90000
        self.allocations={};self.freed=[];self.regions={7};self.cache=[];self.mpu=[]
        self.allocation_requests=[]
        self.handles={};self.files={'/data/chaos/settings.cfg':b'\1'};self.next_fd=3
        self.driver=None;self.apps={};self.pages={};self.nodes={};self.timers={};self.nextnode=0x3c400000
        self.next_timer = 0x3c700000
        self.navigation=[];self.phase='load';self.variant=variant;self.gui_calls=0;self.resident=0
        self.bindings=[]
        for path in (ROOT/'firmwares/n67-3.1.190/symbols').glob('*.toml'):
            self.bindings.extend(tomllib.loads(path.read_text()).get('symbol',[]))
        self.functions={s['address']&~1:s['name'] for s in self.bindings if s['isa']=='thumb'}
        self.functions.update({0xc0f11f4:'kmalloc',0xc0f07a4:'kfree',0xc0f0e7c:'memalign',
            0xc0f0790:'ufree',0xc51dae8:'mpu_alloc',0xc51d970:'mpu_config',0xc51db40:'mpu_release',0xc52c8e0:'cache'})
        abi=tomllib.loads((ROOT/'firmwares/n67-3.1.190/abi/settings.toml').read_text())
        self.cpu.mem_write(0x200a4b1c,struct.pack('<10I',*abi['original_vtable']))
        self.firmware_hook=self.cpu.hook_add(UC_HOOK_CODE,self.hook)
    def args(self):return [self.cpu.reg_read(r) for r in [UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2,UC_ARM_REG_R3]]
    def words(self,p,n=1):return struct.unpack('<'+'I'*n,self.cpu.mem_read(p,4*n))
    def string(self,p):
        if not p:return ''
        out=bytearray()
        for i in range(1024):
            b=self.cpu.mem_read(p+i,1)[0]
            if not b:return out.decode()
            out.append(b)
        raise AssertionError('unterminated string')
    def allocate(self,kind,length,alignment=4):
        field='kernel' if kind=='kernel' else 'user';base=getattr(self,field)
        base=(base+alignment-1)&-alignment;setattr(self,field,base+length+64)
        self.allocations[base]=(kind,length);return base
    def node(self,kind,parent=0):
        self.nextnode+=0x400;p=self.nextnode
        self.nodes[p]={'kind':kind,'parent':parent,'text':'','style':{},'flags':0,'events':[]};return p
    def ret(self,value=0):
        self.cpu.reg_write(UC_ARM_REG_R0,value&0xffffffff);self.cpu.reg_write(UC_ARM_REG_PC,self.cpu.reg_read(UC_ARM_REG_LR))
    def hook(self,uc,address,size,_):
        name=self.functions.get(address)
        if not name:return
        a,b,c,d=self.args();result=0
        if name=='kmalloc':
            self.allocation_requests.append(('kernel',a))
            # Unlike the old unlimited model, reject bundle-sized Kmem use.
            # Mirage reached mm_malloc.c:310 panic for a 229068-byte request.
            assert a <= 16384+63, 'oversized Kmem request would risk firmware panic'
            if self.variant=='no_memory':return self.ret(0)
            result=self.allocate('kernel',a)
        elif name=='memalign':
            self.allocation_requests.append(('user',b))
            count=sum(kind=='user' for kind,_ in self.allocation_requests)
            if self.variant=='bundle_no_memory' and count==1:return self.ret(0)
            if self.variant=='resident_no_memory' and count==2:return self.ret(0)
            result=self.allocate('user',b,a)
        elif name in ('kfree','ufree'):
            assert a in self.allocations,(name,hex(a));assert self.allocations[a][0]==('kernel' if name=='kfree' else 'user')
            self.freed.append(a);del self.allocations[a]
        elif name=='mpu_alloc':
            result=next(i for i in range(8) if i not in self.regions);self.regions.add(result)
        elif name=='mpu_config':
            attr=self.words(uc.reg_read(UC_ARM_REG_SP))[0];self.mpu.append((a,b,c,d,attr))
            assert b%32==0 and c%32==0
            owner=next((p,n) for p,(kind,n) in self.allocations.items() if p<=b<p+n)
            assert b+c<=sum(owner),'MPU region exceeds owned allocation'
            if self.variant=='mpu_failure':result=-4
        elif name=='mpu_release':assert a in self.regions;self.regions.remove(a)
        elif name=='cache':self.cache.append(a)
        elif name=='screen_touch_palm_set':
            assert a in (0,1)
            uc.mem_write(0x200B5CA2,bytes([a]))
            uc.mem_write(0x200B5D86,bytes([a]))
        elif name=='screen_touch_palm_refresh':
            assert a == 1
            uc.mem_write(0x200B5EF8,bytes(uc.mem_read(0x200B5CA0,2)))
        elif name=='nuttx_open':
            path=self.string(a)
            if path not in self.files and not b&2:return self.ret(-2)
            if b&2:self.files[path]=b''
            self.next_fd+=1;result=self.next_fd;self.handles[result]=[path,0]
        elif name=='nuttx_read':
            path,pos=self.handles[a];body=self.files[path][pos:pos+c]
            if body:uc.mem_write(b,body)
            self.handles[a][1]+=len(body);result=len(body)
        elif name=='nuttx_write':
            path,pos=self.handles[a];body=bytes(uc.mem_read(b,c));self.files[path]=self.files[path][:pos]+body
            self.handles[a][1]+=c;result=c
        elif name=='nuttx_close':del self.handles[a]
        elif name=='nuttx_pthread_attr_init':uc.mem_write(a,bytes(12))
        elif name=='nuttx_pthread_attr_setstacksize':
            assert b==16384;uc.mem_write(a+8,struct.pack('<I',b))
        elif name=='nuttx_pthread_create':
            assert self.phase=='ui' and self.words(b+8)[0]==16384
            self.worker=(c,d);uc.mem_write(a,struct.pack('<I',5))
        elif name=='register_driver':
            assert self.string(a)=='/dev/chaos_core';assert c==0;assert not self.driver
            self.driver=b
        elif name=='app_lookup':result=self.apps.get(a,0)
        elif name=='app_install':
            assert self.phase=='ui','NSH phase touched the UI registry';assert c==getattr(self,'page_count',6)
            app=bytes(uc.mem_read(a,60));app_id=struct.unpack_from('<H',app,16)[0]
            assert self.string(self.words(a+8)[0])=='chaos'
            assert self.string(self.words(a+12)[0]).startswith('/data/chaos/assets/')
            assert self.words(a+28)[0]&1
            self.apps[app_id]=a
            for p in self.words(b,c):
                page=bytes(uc.mem_read(p,112));page_id,owner=struct.unpack_from('<HH',page,20)
                assert owner==app_id;assert self.words(p+72)[0]&1;assert self.words(p+96)[0]&1
                self.pages[page_id]=p
        elif name=='launcher_load_app_info':
            assert a in self.apps.values(),'launcher expected app pointer, not ID';result=0x3c300000
        elif name=='launcher_page_insert_icon':assert a==0x3c300000
        elif name=='activity_page_goto':self.navigation.append(a)
        elif name=='activity_page_back':self.navigation.append('back')
        elif name=='activity_page_finish':pass
        elif name in ('lv_obj_create','lv_label_create','lv_img_create','lv_bar_create','settings_row_create'):
            self.gui_calls+=1;assert self.phase=='ui';result=self.node(name,a)
        elif name=='lv_obj_class_create_obj':
            self.gui_calls+=1;assert self.phase=='ui'
            assert self.string(self.words(a+20)[0])=='bar','progress allocated the wrong native class'
            assert (self.words(a+28)[0]>>4)&0xffff==96,'bar allocation cannot hold its fields'
            result=self.node('lv_bar_create',b)
        elif name=='lv_obj_class_init_obj':assert self.nodes[a]['kind']=='lv_bar_create'
        elif name=='lv_obj_invalidate':pass
        elif name=='lv_obj_set_local_style_prop':
            self.nodes[a]['style'][b]=c
        elif name=='lv_obj_set_size':self.nodes[a]['size']=(b,c)
        elif name=='lv_label_set_text':self.nodes[a]['text']=self.string(b)
        elif name=='lv_img_set_src':self.nodes[a]['source']=self.string(b)
        elif name=='lv_obj_add_flag':self.nodes[a]['flags']|=b
        elif name=='lv_obj_clear_flag':self.nodes[a]['flags']&=~b
        elif name=='lv_obj_remove_style_all':self.nodes[a]['style'].clear()
        elif name=='lv_obj_get_scroll_x':result= self.nodes[a].get('scroll_x',0)
        elif name=='lv_obj_get_scroll_y':result= self.nodes[a].get('scroll_y',0)
        elif name=='lv_obj_scroll_to_x':
            assert c==0
            self.nodes[a]['scroll_x']=b
        elif name=='lv_obj_scroll_to_y':
            assert c==0
            self.nodes[a]['scroll_y']=b
        elif name=='lv_obj_update_layout':assert a in self.nodes
        elif name=='lv_obj_set_scroll_dir':self.nodes[a]['scroll_dir']=b
        elif name in ('lv_obj_set_scrollbar_mode','lv_bar_set_range','lv_bar_set_value'):pass
        elif name=='lv_obj_add_event_cb':self.nodes[a]['events'].append((b,c,d));result=0x3c500000
        elif name=='lvx_font_create':
            assert self.string(a)=='MiSans-Medium';assert b in (20,24,26,28,32,36,40) and c==0
            result=0x3c600000+b*64
        elif name=='lv_timer_create':
            assert self.phase == 'ui'
            result = self.next_timer
            self.next_timer += 32
            self.timers[result] = (a, b, c)
        elif name=='lv_timer_del':self.timers.pop(a,None)
        elif name=='lv_obj_delete':self.nodes.pop(a,None)
        elif name=='property_get':
            value={'ro.product.model':'Xiaomi Smart Band 9 Pro','ro.build.version':'3.1.190',
              'ro.build.customer_version':'CONBINE_LTALM054_T1190_09161923_release_6006'}.get(self.string(a),'')
            uc.mem_write(b,value.encode()+b'\0');result=len(value)
        elif name=='nuttx_clock_gettime':uc.mem_write(b,struct.pack('<qi',1735689600,0))
        elif name.startswith('settings_'):pass
        else:raise AssertionError('unhandled native service '+name)
        self.ret(result)
    def call(self,address,*args,count=3000000):
        for reg,value in zip([UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2,UC_ARM_REG_R3],(*args,0,0,0,0)):
            self.cpu.reg_write(reg,value)
        self.cpu.reg_write(UC_ARM_REG_SP,0x2015e000);self.cpu.reg_write(UC_ARM_REG_LR,self.stop|1)
        self.cpu.reg_write(UC_ARM_REG_XPSR,0x1000000)
        self.cpu.emu_start(address|1,self.stop,count=count)
        assert self.cpu.reg_read(UC_ARM_REG_PC)==self.stop,'native operation did not return'
        return self.cpu.reg_read(UC_ARM_REG_R0)
    def stage(self,resources,bundle):
        self.files['/data/chaos/n67-stage1.bin']=resources['n67-stage1.bin']
        self.files['/data/chaos/chaos_core.n67b']=bundle
        first=(ROOT/'build/n67-3.1.190/loader/stage0.bin').read_bytes()
        base=0x3cf7f000;self.cpu.mem_write(base,first)
        request=[0x314e4843,len(resources['n67-stage1.bin']),zlib.adler32(resources['n67-stage1.bin']),
                 len(bundle),zlib.adler32(bundle),0x7fffffff,0,0,0xff]
        self.cpu.mem_write(base+8,struct.pack('<9I',*request))
        if self.variant=='wrong_identity':self.cpu.mem_write(0x0c080810,b'9')
        if self.variant=='changed_build':self.cpu.mem_write(0x0c080850,b'OTHER_BUILD\0')
        if self.variant=='corrupt_file':self.files['/data/chaos/chaos_core.n67b']=bundle[:-1]+bytes([bundle[-1]^1])
        if self.variant=='short_file':self.files['/data/chaos/n67-stage1.bin']=resources['n67-stage1.bin'][:-1]
        # The stage verifies the whole bundle with a per-byte Adler loop, so the
        # instruction budget scales with the resident image size.
        self.call(base, count=3_000_000 + 42 * len(bundle))
        return self.words(base+28,4)
    def click(self,p):
        callback=next(callback for callback,code,_ in self.nodes[p]['events'] if code==7)
        event=0x20002000
        # Deliberately poison padding: adapter must read byte+8, not a word.
        self.cpu.mem_write(event,struct.pack('<II',p,p)+bytes([7,0xa5,0xa5,0xa5])+bytes(16))
        return self.call(callback,event)
    def mount(self,page_id):
        page=self.pages[page_id];root=self.node('root')
        self.cpu.mem_write(page+44,struct.pack('<I',root))
        self.call(self.words(page+72)[0],page,root,0)
        self.call(self.words(page+76)[0],page)
        return root

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ap',type=Path)
    parser.add_argument('directory',type=Path,nargs='?',default=ROOT/'dist/n67-3.1.190')
    parser.add_argument('--loader-only',action='store_true',help='Check staged loading and allocation cleanup without UI layout assertions')
    args=parser.parse_args()
    ap=args.ap.read_bytes()
    assert hashlib.sha256(ap).hexdigest()=='3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f'
    # Use exact firmware class data and real bar constructor/setter instructions.
    # Previously these calls were mocked by name, hiding a LED/bar type mismatch.
    widget=Machine(ap);widget.phase='ui'
    symbols={s['name']:s['address'] for s in widget.bindings}
    bar_class=symbols['lv_bar_class']
    assert widget.string(widget.words(bar_class+20)[0])=='bar'
    size=(widget.words(bar_class+28)[0]>>4)&0xffff
    assert size==96
    for name in ('lv_bar_set_range','lv_bar_set_value'):
        widget.functions.pop(symbols[name]&~1)
    widget.functions[0xc23b38a]='lv_obj_invalidate'
    bar=widget.node('lv_bar_create')
    canary=bytes([0xa5])*16
    widget.cpu.mem_write(bar+size,canary)
    widget.call(widget.words(bar_class+4)[0],bar_class,bar)
    widget.call(symbols['lv_bar_set_range'],bar,0,100)
    widget.call(symbols['lv_bar_set_value'],bar,65,0)
    assert widget.words(bar+36)[0]==65
    assert bytes(widget.cpu.mem_read(bar+size,16))==canary
    # Reproduce the rejected binding: actual LED wrapper's class is 44 bytes;
    # a real bar range write overwrites the guard immediately after it.
    led_literal=widget.words(0xc24fd68)[0]
    assert widget.string(widget.words(led_literal+20)[0])=='led'
    led_size=(widget.words(led_literal+28)[0]>>4)&0xffff
    assert led_size==44
    led=widget.node('led');widget.cpu.mem_write(led+led_size,canary)
    widget.call(symbols['lv_bar_set_range'],led,0,100)
    assert bytes(widget.cpu.mem_read(led+led_size,16))!=canary,'old symbol did not reproduce its bounds violation'
    print('N67 native bar constructor/setters: 96-byte bar guarded; former 44-byte LED binding reproduced overrun')
    resources,_=build_runtime(ROOT/'build/n67-3.1.190/loader')
    directory=args.directory
    bundle,_=build_bundle((directory/'chaos_core.elf').read_bytes(),'chaos_n67_load')
    checks=1
    for variant in ('no_memory','bundle_no_memory','resident_no_memory','mpu_failure','wrong_identity','corrupt_file','short_file'):
        m=Machine(ap,variant);result=m.stage(resources,bundle)
        assert result[0]!=0 and not m.driver and not m.apps;assert not m.allocations;assert m.regions=={7};assert not m.handles
        checks+=1
    # Both native stages and Core must accept the user's version-only policy.
    m=Machine(ap,'changed_build');result=m.stage(resources,bundle)
    assert result[0]==0 and m.driver and not m.apps and m.gui_calls==0
    assert not m.handles;assert len(m.allocations)==1;assert m.regions=={7,result[3]}
    assert m.mpu[-1][3]==0,'mutable resident image is not RWX'
    assert len(m.cache)==4,'both stage and resident cache publication must run'
    assert m.allocation_requests==[
        ('kernel',((len(resources['n67-stage1.bin'])+31)&~31)+31),
        ('user',len(bundle)),('user',(result[2]+31)&~31)], 'temporary bundle must use user heap'
    if args.loader_only:
        print(f'N67 ARM loader checks passed: {checks+1}; temporary bundle uses user heap; firmware services remain modeled')
        return
    m.phase='ui';command=0x20003000;m.cpu.mem_write(command,b'R')
    assert m.call(m.words(m.driver+12)[0],0,command,1)==1;assert set(m.pages)=={0,1,2,3,7,8}
    status=0x20004000;assert m.call(m.words(m.driver+8)[0],0,status,12)==12
    assert bytes(m.cpu.mem_read(status,9))==b'CHN1'+bytes(4)+b'\1'
    timers=len(m.timers);assert m.call(m.words(m.driver+12)[0],0,command,1)==1;assert len(m.timers)==timers
    checks+=1
    timer,callback=next((timer,values[0]) for timer,values in m.timers.items() if values[1]==400)
    m.call(callback,timer)
    count_callback=m.words(0x200a4b1c+20)[0]
    kind_callback=m.words(0x200a4b1c+4)[0]
    assert m.call(count_callback,0,0)==15
    assert m.call(kind_callback,0,14,0)==253
    app_timers = set(m.timers)
    assert m.worker and [m.timers[timer][1] for timer in app_timers] == [150]
    checks+=1
    root=m.mount(0)
    assert any(n.get('source','').endswith('home_header.bin') for n in m.nodes.values())
    assert not any(n.get('source','').endswith('home_content.bin') for n in m.nodes.values())
    assert not any(n['text'] in ('CPU占用','内存占用','存储占用') for n in m.nodes.values())
    tools=next(n for n in m.nodes.values() if n['text']=='工具')
    assert (tools['style'][7],tools['style'][8])==(20,6)
    assert not any(n['text']=='文件管理' for n in m.nodes.values())
    for title,y,active in [('更多',56,True)]:
        caption=next(n for n in m.nodes.values() if n['text']==title)
        surface=caption['parent'];card=m.nodes[surface]
        assert card['parent']==tools['parent'] and card['size']==(324,106)
        assert (card['style'][7],card['style'][8],card['style'][11])==(6,y,36)
        assert card['style'][32]==0xff262626
        assert (caption['style'][9],caption['style'][7],caption['style'][8])==(7,20,0)
        assert bool(card['flags']&2)==active and bool(card['events'])==active
        assert m.nodes[card['parent']]['scroll_dir']==0xc
        if active:
            m.click(surface);assert m.navigation[-1]&65535==3
    tools_root=m.mount(3)
    surface, = (p for p, n in m.nodes.items()
                if n['parent'] == tools_root and not n['events'])
    title=next(n for n in m.nodes.values() if n['parent']==surface and n['text']=='更多')
    assert title['style'][8]==35
    empty=next(n for n in m.nodes.values() if n['text']=='暂无已启用功能')
    assert not any(n['text']=='文件管理' for n in m.nodes.values())
    assert m.nodes[empty['parent']]['parent']==surface
    assert m.nodes[empty['parent']]['scroll_dir']==0xc
    section=next(n for n in m.nodes.values() if n['parent']==empty['parent'] and n['text']=='工具')
    assert (section['style'][7],section['style'][8])==(20,6)
    back=next(p for p,n in m.nodes.items() if n['parent']==surface and n['events'] and n.get('size')==(72,72))
    m.click(back);assert m.navigation[-1]=='back'
    checks+=1
    more=next(p for p,n in m.nodes.items() if n['events'] and n.get('size')==(72,72) and n['style'].get(7)==258)
    m.click(more);assert m.navigation[-1]&65535==1
    checks+=1
    m.mount(1)
    assert not any(n['text']=='插件管理' for n in m.nodes.values())
    about=next(n['parent'] for n in m.nodes.values() if n['text']=='关于')
    while not m.nodes[about]['events']:about=m.nodes[about]['parent']
    m.click(about);assert m.navigation[-1]&65535==2
    manager=next(n['parent'] for n in m.nodes.values() if n['text']=='模块管理')
    m.click(manager);assert m.navigation[-1]&65535==7
    m.mount(7)
    assert any(n['text']=='暂无可管理模块' for n in m.nodes.values())
    m.mount(2)
    assert any(n['text'].replace('\n',' ')=='Xiaomi Smart Band 9 Pro' for n in m.nodes.values())
    assert any(n['text']=='3.1.190' for n in m.nodes.values())
    assert any(n['style'].get(32)==0xff262626 for n in m.nodes.values())
    assert {0x3c600000+s*64 for s in (24,28,32,40)}.issubset({n['style'].get(87) for n in m.nodes.values()})
    back=next(p for p,n in m.nodes.items() if n['events'] and n.get('size')==(72,72) and n['style'].get(7)==6)
    m.click(back);assert m.navigation[-1]=='back'
    checks+=1
    for page in m.pages.values():
        before=len(m.timers)
        m.call(m.words(page+88)[0],page) # pause
        assert len(m.timers)<=before
        m.call(m.words(page+96)[0],page) # ui_destroy
    assert set(m.timers) == app_timers, 'page-owned timers survived destruction'
    checks+=1
    print(f'N67 actual ARM stage/Core checks passed: {checks}; alloc/MPU/cache/VFS/GUI are modeled boundaries; NOT device validation')
if __name__=='__main__':main()
