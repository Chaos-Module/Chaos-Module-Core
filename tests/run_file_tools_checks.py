#!/usr/bin/env python3
"""Actual Core/module/decoder ARM instructions; VFS, allocator and GUI are models."""
import argparse
from io import BytesIO
import hashlib
import json
from pathlib import Path
import struct
from PIL import Image
from run_official_cube_checks import MultiCubeProbe
from run_motion_checks import N67MotionProbe as OfficialN67Machine

class P67Files(MultiCubeProbe):
    def __init__(self,ap,packages):
        super().__init__(ap,packages)
        from unicorn import UC_HOOK_CODE
        self.invalidated=set()
        self.services[0x1c0596d4]=self.invalidate
        self.cpu.hook_add(UC_HOOK_CODE,self.run_service,begin=0x1c0596d4,end=0x1c0596d4)
    def invalidate(self,pointer):
        assert not any(node.get('native_image',(None,))[0]==pointer for node in self.nodes.values())
        self.invalidated.add(pointer);return 0
    def unlink(self,pointer):
        path=self.name(pointer)
        if path.startswith(b'/data/photos/'):
            if path in self.unlink_failures:return -5
            if path not in self.files:return -2
            del self.files[path];return 0
        return super().unlink(pointer)
    def open(self,pointer,flags):
        if flags==0x1c01 and self.name(pointer)==b'/data':
            fd=next(fd for fd in range(3,40) if fd not in self.handles)
            self.handles[fd]=(b'/data',0);return fd
        return super().open(pointer,flags)
    def read(self,fd,target,length):
        path,offset=self.handles[fd]
        if path in self.directories and path!=b'/data':
            assert length==98
            children=sorted(p for p in self.directories|self.files.keys() if p.rsplit(b'/',1)[0]==path)
            if offset==len(children):return 0
            child=children[offset]
            kind=10 if child in self.symlinks else 4 if child in self.directories else 8
            self.cpu.mem_write(target,struct.pack('<B97s',kind,child.rsplit(b'/',1)[1]))
            self.handles[fd]=(path,offset+1);return 98
        return super().read(fd,target,length)
    def gui(self,name,a,b,c,d):
        if name=='lv_image_set_src' and self.cpu.mem_read(b,1)[0]==0x19:
            magic,cf,flags,w,h,stride,_=struct.unpack('<BBHHHHH',self.cpu.mem_read(b,12))
            length,pixels=self.words(b+12,2)
            assert (magic,cf,flags,stride,length)==(0x19,0x10,0,w*4,w*h*4)
            self.nodes[a]['native_image']=(b,pixels,w,h)
            self.nodes[a]['pixels']=bytes(self.cpu.mem_read(pixels,length))
            return 0
        return super().gui(name,a,b,c,d)
    def free(self,pointer):
        assert not any(pointer in node.get('native_image',())[:2] for node in self.nodes.values())
        return super().free(pointer)

class N67Files(OfficialN67Machine):
    def hook(self,uc,address,size,data):
        name=self.functions.get(address);a,b,*_=self.args()
        if name=='image_cache_drop':
            assert not any(node.get('native_image',(None,))[0]==a for node in self.nodes.values())
            self.invalidated.add(a);return self.ret(0)
        if name=='nuttx_unlink' and self.string(a) in self.unlink_failures:return self.ret(-5)
        if name=='nuttx_read':
            path,_=self.handles[a]
            if path.startswith('@directory'):
                body=bytearray(self.files[path])
                for offset in range(0,len(body),98):
                    filename=bytes(body[offset+1:offset+98]).split(b'\0',1)[0].decode()
                    if '/data/photos/'+filename in self.symlinks:body[offset]=10
                self.files[path]=bytes(body)
        if name=='lv_img_set_src' and self.cpu.mem_read(b,1)[0]==5:
            header,length,pixels=self.words(b,3);w=header>>10&2047;h=header>>21&2047
            assert header&1023==5 and length==w*h*4
            self.nodes[a]['native_image']=(b,pixels,w,h)
            self.nodes[a]['pixels']=bytes(self.cpu.mem_read(pixels,length))
            return self.ret(0)
        if name in ('user_free','ufree'):
            assert not any(a in node.get('native_image',())[:2] for node in self.nodes.values())
        return super().hook(uc,address,size,data)

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ap',type=Path);parser.add_argument('build',type=Path);args=parser.parse_args()
    report=json.loads((args.build/'build-report.json').read_text());packages=report['cube_intake']['packages']
    ap=args.ap.read_bytes();assert hashlib.sha256(ap).hexdigest()==report['firmware_ap_sha256']
    n67=report['device_id']=='n67';key=lambda s:s if n67 else s.encode()
    m=N67Files(ap,packages[0]['module_path']) if n67 else P67Files(ap,packages)
    if n67: m.regions = {0, 1, 2, 3}
    m.symlinks=set();m.invalidated=set();m.unlink_failures=set()
    m.worker_instruction_budget=max(60_000_000,sum(p["size_bytes"] for p in packages)*200)
    for item in packages:m.files[key(item['inbox'])]=(args.build/item['artifact']).read_bytes()
    if n67:
        assert m.stage({'n67-stage1.bin':(args.build/'assets/n67-stage1.bin').read_bytes()},(args.build/'assets/chaos_core.n67b').read_bytes())[0]==0
        m.phase='ui';m.owner(True);m.cpu.mem_write(0x20003000,b'R')
        assert m.call(m.words(m.driver+12)[0],0,0x20003000,1)==1
        assert m.advance()==1_000_000
    else:
        m.files[b'/data']=struct.pack('<B97s',4,b'photos');m.boot((args.build/'chaos_core.ko').read_bytes())
    assert m.advance()==1_000_000
    for item in packages:assert m.files[key(item['status'])]==b'verified\n'
    for item in packages:m.files[key(item['load_request'])]=b'1'
    assert m.advance()==1_000_000
    m.tick(150);assert m.advance()==1_000_000
    m.directories.add(key('/data/photos'))
    text=('a'*254+'测试'+'z'*440).encode()
    m.files[key('/data/photos/notes.txt')]=text
    m.files[key('/data/photos/victim.txt')]=b'preserve until confirmation'
    pictures={}
    for kind in ('PNG','JPEG','BMP'):
        image=Image.new('RGB',(20,10),(240,12,40));stream=BytesIO();image.save(stream,kind)
        filename='image.'+kind.lower();pictures[filename]=stream.getvalue();m.files[key('/data/photos/'+filename)]=stream.getvalue()
    root=m.mount(3)
    def nodes():
        found={root}
        while True:
            children={p for p,node in m.nodes.items() if node['parent'] in found}
            if children<=found:break
            found|=children
        return {p:node for p,node in m.nodes.items() if p in found}
    def names():return {node['text'].replace('\n','') for node in nodes().values() if node['text']}
    def select(title, settle=True):
        pointer,=(p for p,node in nodes().items() if node['text'].replace('\n','')==title)
        while not m.nodes[pointer]['events']:pointer=m.nodes[pointer]['parent']
        m.click(pointer);m.tick(150);m.tick(150)
        if settle: m.frame(4000)
    def header_back(settle=True, surface=None):
        pointer, = (p for p, node in nodes().items()
                    if node['events'] and node.get('size') == (72, 72)
                    and node['style'].get(7) == 6
                    and (surface is None or node['parent'] == surface))
        m.click(pointer);m.tick(150);m.tick(150)
        if settle: m.frame(4000)
    def confirm():
        pointer,=(p for p,node in nodes().items() if node['events'] and node.get('size')==(72,72) and node['style'].get(7)==258)
        m.click(pointer);m.tick(150);m.tick(150);m.frame(4000)
    select('文件管理');select('photos');select('notes.txt')
    assert {'文件名','路径','查看文件(图片)','删除文件'}<=names() and '返回' not in names()
    assert sum(node['text'].replace('\n','') == '/data/photos/notes.txt' for node in nodes().values()) == 1
    select('查看文件(文本)');assert '文本查看' in names()
    panel,=(node for node in nodes().values() if node.get('size',(0,0))[0]==324
            and node.get('size',(0,0))[1]>=480)
    assert '路径' not in names() and '返回' not in names()
    assert (panel['style'].get(7),panel['style'].get(8),panel['style'].get(11))==(6,86,36)
    buttons = [m.nodes[node['parent']] for node in nodes().values()
               if node['text'] in ('上一页','下一页')]
    assert len(buttons) == 2 and buttons[0]['style'][8] == buttons[1]['style'][8]
    assert any('测' in node['text'] for node in nodes().values())
    assert not any('试' in node['text'] for node in nodes().values())
    select('下一页');assert any(node['text'].startswith('试') for node in nodes().values())
    select('上一页');assert any('测' in node['text'] for node in nodes().values())
    header_back();select('查看文件(HEX)');assert 'HEX查看' in names()
    assert any(node['text'].startswith('00000000\n61 61 61 61') for node in nodes().values())
    select('下一页');assert any(node['text'].startswith('00000020\n') for node in nodes().values())
    header_back();header_back()
    for filename in pictures:
        select(filename)
        before=set(m.allocations)
        select('查看文件(图片)')
        native,=(node for node in nodes().values() if 'native_image' in node)
        assert native['native_image'][2:]==(20,10)
        assert abs(native['pixels'][0]-40)<=3 and abs(native['pixels'][2]-240)<=3
        extra=set(m.allocations)-before
        assert len(extra)==2 # retained pixels and descriptor, all scratch freed
        header_back();assert not extra&set(m.allocations)
        assert native['native_image'][0] in m.invalidated
        header_back()
    # Plain data is not treated as an image, and failed decode releases all buffers.
    select('notes.txt');before=set(m.allocations);select('查看文件(图片)')
    assert any('无法查看图片' in node['text'] for node in nodes().values())
    assert not any('native_image' in node for node in nodes().values())
    assert set(m.allocations)==before
    header_back();header_back();select('victim.txt')
    victim = key('/data/photos/victim.txt')
    detail, = [h for h, n in nodes().items() if n['text'] == '删除文件']
    def local_x(handle):
        return struct.unpack('<i', struct.pack('<I', m.nodes[handle]['style'][7]))[0]

    def x_of(handle):
        return local_x(handle) + local_x(m.nodes[handle]['parent'])

    def check_rear(handle, front_x):
        clip = m.nodes[handle]['parent']
        assert m.nodes[clip]['size'] == m.nodes[handle]['size'] == (336, 480)
        assert local_x(clip) + 336 == front_x
        assert abs(3 * x_of(handle) + 336 - front_x) <= 2

    def page_of(handle):
        while m.nodes[m.nodes[handle]['parent']]['parent'] != root:
            handle = m.nodes[handle]['parent']
        assert m.nodes[handle]['size'] == (336,480)
        return handle

    old_page = page_of(detail)
    select('删除文件', settle=False)
    prompt, = [h for h, n in nodes().items() if n['text'] == '确认删除吗']
    confirm_page = page_of(prompt)
    assert victim in m.files and x_of(old_page) == 0 and x_of(confirm_page) == 336
    assert m.nodes[confirm_page]['style'][8] == 0
    confirm_buttons = [n for n in nodes().values()
                       if n['parent'] == confirm_page and n.get('size') == (72,72) and n['events']]
    assert {n['style'][7] for n in confirm_buttons} == {6, 258}
    m.frame(64)
    forward_x = x_of(confirm_page)
    assert -112 < x_of(old_page) < 0 < forward_x < 336
    check_rear(old_page, forward_x)
    header_back(settle=False, surface=confirm_page)
    assert prompt in nodes() and old_page not in nodes() and victim in m.files
    assert x_of(confirm_page) == forward_x
    detail, = [h for h, n in nodes().items()
               if n['text'] == '删除文件' and page_of(h) != confirm_page]
    detail_page = page_of(detail)
    check_rear(detail_page, forward_x)
    m.frame(80)
    assert forward_x < x_of(confirm_page) < 336
    check_rear(detail_page, x_of(confirm_page))
    m.frame(4000)
    assert prompt not in nodes() and x_of(detail_page) == 0 and victim in m.files
    select('删除文件', settle=False)
    m.symlinks.add(victim);confirm()
    assert victim in m.files and '删除失败，文件未移除' in names()
    m.symlinks.clear();m.unlink_failures.add(victim);confirm()
    assert victim in m.files and '删除失败，文件未移除' in names()
    m.unlink_failures.clear();confirm();assert victim not in m.files and '已删除文件' in names()
    assert '上一级' in names() and 'victim.txt' not in names()
    # Disabling the module while an image is mounted first destroys its native
    # widgets, invalidates the owned image source and releases all pixels.
    select('image.png');before=set(m.allocations);select('查看文件(图片)')
    native,=(node for node in nodes().values() if 'native_image' in node)
    extra=set(m.allocations)-before
    package=next(p for p in packages if p['id']=='file_management')
    m.files[key(package['disable_request'])]=b'1'
    assert m.advance()==1_000_000;m.tick(150);assert m.advance()==1_000_000
    assert m.files[key(package['load_result'])]==b'disabled\n'
    assert not extra&set(m.allocations) and native['native_image'][0] in m.invalidated
    assert not m.handles
    print(report['target_id']+': native text/HEX pagination, PNG/JPEG/BMP pixels, descriptor layout, image release, delete cancellation/confirmation and directory refresh passed; device validation pending.')

if __name__=='__main__':main()
