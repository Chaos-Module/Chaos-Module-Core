#!/usr/bin/env python3
"""Run the all-module Core and real ARM Cube images together. VFS/UI/tasks are
models; P67 uses its exact firmware loader, N67 its real materializer.
"""
import argparse
import hashlib
import json
from pathlib import Path
import struct

from run_p67_cube_intake_checks import CubeUiProbe,CATALOG,SNAPSHOT,STATUS_REPLY
from run_n67_cube_checks import IntakeMachine


class MultiCubeProbe(CubeUiProbe):
    def __init__(self,ap,packages):
        super().__init__(ap,packages[0])
        self.managed=set()
        for package in packages:
            self.managed.update(package[key].encode() for key in
                ('stage','status_stage','module_stage','load_result_stage','enabled_stage'))
        self.managed.update((CATALOG+b'.stage',SNAPSHOT+b'.stage',STATUS_REPLY+b'.stage',
                             b'/data/chaos/disable-touch-palm.cfg.tmp'))
    def open(self,pointer,flags):
        path=self.name(pointer)
        if flags==0x1c01:
            if path in self.files:return -20
            if path not in self.directories:return -2
            fd=next(fd for fd in range(3,40) if fd not in self.handles)
            self.handles[fd]=(path,0);return fd
        return super().open(pointer,flags)
    def write(self,fd,source,length):
        assert not self.ui_phase, 'manager must not write files on the UI owner'
        path,offset=self.handles[fd]
        assert path in self.managed and offset==len(self.files[path]),path
        count=min(length,79)
        self.files[path]+=bytes(self.cpu.mem_read(source,count))
        self.handles[fd]=(path,offset+count)
        return count
    def on_activate(self,cpu,address,size,data):
        descriptor=next(d for d in self.registrations if self.words(d+20)[0]&~1==address)
        # Core now always publishes the palm tail, so every module sees 36.
        self.expected_host_size=36
        return super().on_activate(cpu,address,size,data)


class OfficialN67Machine(IntakeMachine):
    def __init__(self,ap,module_path):
        super().__init__(ap,module_path)
        self.rename_failures=set()
    def hook(self,uc,address,size,data):
        name=self.functions.get(address)
        a,b,*_=self.args()
        if name=='nuttx_rename' and self.string(b) in self.rename_failures:
            return self.ret(-5)
        if name=='nuttx_write':
            assert self.phase=='worker', 'manager must not write files on the UI owner'
        return super().hook(uc,address,size,data)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ap',type=Path);parser.add_argument('build',type=Path)
    args=parser.parse_args()
    report=json.loads((args.build/'build-report.json').read_text())
    ap=args.ap.read_bytes();assert hashlib.sha256(ap).hexdigest()==report['firmware_ap_sha256']
    packages=report['cube_intake']['packages']
    assert {item['id'] for item in packages}=={'file_management','resource_monitor','screen_cover'}
    archives={item['id']:(args.build/item['artifact']).read_bytes() for item in packages}
    for item in packages:assert hashlib.sha256(archives[item['id']]).hexdigest()==item['package_sha256']
    n67=report['device_id']=='n67'
    def boot(saved=None, directories=None):
        if n67:
            machine=OfficialN67Machine(ap,packages[0]['module_path'])
        else:
            machine=MultiCubeProbe(ap,packages)
        def path(text):return text if n67 else text.encode()
        machine.worker_instruction_budget=60_000_000
        for item in packages:
            assert item['default_enabled'] is True and item['bundled_asset']
            machine.files[path(report['core_asset_directory']+'/'+item['bundled_asset'])]=archives[item['id']]
        if saved:machine.files.update(saved)
        if directories:machine.directories.update(directories)
        if n67:
            assert machine.stage({'n67-stage1.bin':(args.build/'assets/n67-stage1.bin').read_bytes()},
                                 (args.build/'assets/chaos_core.n67b').read_bytes())[0]==0
            machine.cpu.mem_write(0x200B5EF8, b'\x01')  # firmware default: palm on
            machine.phase='ui';machine.owner(True);machine.cpu.mem_write(0x20003000,b'R')
            assert machine.call(machine.words(machine.driver+12)[0],0,0x20003000,1)==1
            assert machine.advance()==1_000_000
        else:
            machine.files[b'/data']=struct.pack('<B97s',4,b'photos')
            machine.cpu.mem_write(0x2013F43A, b'\x01')  # firmware default: palm on
            machine.boot((args.build/'chaos_core.ko').read_bytes())
        return machine
    m=boot()
    def key(text):return text if n67 else text.encode()
    roots={};visible=None
    def visible_nodes():
        nodes={roots[visible]}
        while True:
            children={p for p,node in m.nodes.items() if node['parent'] in nodes}
            if children<=nodes:break
            nodes|=children
        return {p:node for p,node in m.nodes.items() if p in nodes}
    def names():return {node['text'].replace('\n','') for node in visible_nodes().values() if node['text']}
    def mount(ident):
        nonlocal visible
        roots[ident]=m.mount(ident);visible=ident
    def select(text):
        target,=(p for p,node in visible_nodes().items() if node['text'].replace('\n','')==text)
        while not m.nodes[target]['events']:target=m.nodes[target]['parent']
        m.click(target);m.tick(150)
    def put(path,body):m.files[key(path)]=body
    def request(item,operation,expected):
        put(item[operation],b'1')
        assert m.advance()==1_000_000
        m.tick(150)
        assert m.advance()==1_000_000
        assert m.files[key(item['load_result'])]==expected
    def pause(ident):
        if n67:m.phase='ui';m.owner(True)
        else:m.ui_phase=True
        m.call(m.words(m.pages[ident]+(88 if n67 else 92))[0],m.pages[ident])
    def resume(ident):
        nonlocal visible
        visible=ident
        if n67:m.phase='ui';m.owner(True)
        else:m.ui_phase=True
        m.call(m.words(m.pages[ident]+(76 if n67 else 80))[0],m.pages[ident])
    def back():
        header, = (p for p,node in visible_nodes().items() if node['events']
                   and node.get('size')==(72,72) and node['style'].get(7)==6)
        m.click(header);m.tick(150)
    for path,body in {'/proc/cpuload':b'67.5%\n','/proc/meminfo':b'Umem: 16384 2048 14336 1024 2 1\n',
                      '/proc/fs/usage':b'littlefs 128M 48M 80M /data\n'}.items():put(path,body)
    files=next(item for item in packages if item['id']=='file_management')
    resources=next(item for item in packages if item['id']=='resource_monitor')
    # Fresh installer: archives come from immutable installed assets, with no
    # simulated phone delivery or .load request. Both activations await UI.
    for item in packages:
        assert item['id'].encode() in m.files[key('/data/chaos/cube.catalog')]
        assert m.files[key(item['load_result'])]==b'waiting_ui\n'
    m.tick(150);assert m.advance()==1_000_000
    for item in packages:assert m.files[key(item['load_result'])]==b'active\n'
    mount(0)
    m.tick(1000)
    assert {'CPU占用','内存占用','存储占用','67.5%'}<=names(),names()
    saved=resources['settings_directory']+'/fixture';put(saved,b'preserve')
    pause(0);mount(3)
    # Screen cover shares the Tools page; its one switch drives the host palm
    # capability, which n67 must report as unavailable rather than guess.
    select('遮盖熄屏')
    assert '关闭遮盖熄屏' in names(), names()
    if n67:
        palm=0x200B5EF8
        assert m.cpu.mem_read(palm,1)==b'\x01'
        select('关闭遮盖熄屏')
        assert m.cpu.mem_read(palm,1)==b'\x00'
        assert m.advance()==1_000_000
        assert m.files['/data/chaos/disable-touch-palm.cfg']==b'\x01'
    else:
        palm=0x2013F43A
        assert m.cpu.mem_read(palm,1)==b'\x01'
        select('关闭遮盖熄屏')
        assert m.cpu.mem_read(palm,1)==b'\x00'
        assert m.advance()==1_000_000
        assert m.files[key('/data/chaos/disable-touch-palm.cfg')]==b'\x01'
    back()
    assert '遮盖熄屏' in names()
    select('文件管理')
    assert {'文件管理','当前路径','刷新'}<=names(),names()
    request(resources,'disable_request',b'disabled\n')
    assert '当前路径' in names() # stopping the sampler does not close another module's page
    assert m.files[key(saved)]==b'preserve'
    pause(3);resume(0)
    assert 'CPU占用' not in names()
    assert b'file_management active' in m.files[key('/data/chaos/cube.status')]
    # Core More retains management even when a module is inactive or has no page.
    pause(0);mount(1);select('插件管理')
    assert m.navigation[-1]&65535==4
    pause(1);mount(4)
    assert {'插件管理','文件管理','资源监测','遮盖熄屏','未启用'}<=names(),names()
    select('资源监测');assert '开启' in names() and '进入插件页面' in names()
    select('开启')
    assert m.advance()==1_000_000;m.tick(150);assert m.advance()==1_000_000;m.tick(150)
    assert m.files[key(resources['load_result'])]==b'active\n'
    assert '此插件没有独立页面' in names()
    assert m.files[key(resources['enabled_path'])]==b'1'
    # A preference commit failure must leave the running module and previous
    # durable state intact, expose an error, and allow a later retry.
    m.rename_failures.add(key(resources['enabled_path']))
    select('开启');assert m.advance()==1_000_000;m.tick(150)
    assert m.files[key(resources['enabled_path'])]==b'1'
    assert b'resource_monitor active' in m.files[key('/data/chaos/cube.status')]
    assert '文件读写失败，请重试' in names()
    m.rename_failures.clear()
    select('开启')
    assert m.advance()==1_000_000;m.tick(150);assert m.advance()==1_000_000;m.tick(150)
    assert m.files[key(resources['enabled_path'])]==b'0'
    assert m.files[key(resources['load_result'])]==b'disabled\n'
    back();select('文件管理');select('进入插件页面')
    assert m.navigation[-1]&65535==3
    pause(4);resume(3);assert '当前路径' in names()
    back();assert m.navigation[-1]=='back'
    pause(3);resume(4);assert '开启' in names()
    pause(4);resume(3);assert '工具' in names() and '当前路径' not in names()
    # A new Core instance models restart. A manual disable survives, while the
    # other official module still starts, and user settings remain untouched.
    saved_files=dict(m.files);saved_files.pop(key('/dev/cube'),None)
    m=boot(saved_files,set(m.directories))
    m.tick(150);assert m.advance()==1_000_000
    # The saved switch value is applied once at startup on both targets.
    assert m.cpu.mem_read(0x200B5EF8 if n67 else 0x2013F43A,1)==b'\x00'
    assert b'file_management active' in m.files[key('/data/chaos/cube.status')]
    assert b'resource_monitor disabled' in m.files[key('/data/chaos/cube.status')]
    assert m.files[key(saved)]==b'preserve'
    assert not m.handles
    # Corrupt bundle and malformed preference fail closed at cold start. The
    # other independently verified module is still allowed to activate.
    bundle=key(report['core_asset_directory']+'/'+resources['bundled_asset'])
    damaged=archives[resources['id']][:-1]+bytes([archives[resources['id']][-1]^1])
    m=boot({bundle:damaged});m.tick(150);assert m.advance()==1_000_000
    assert m.files[key(resources['load_result'])]==b'unverified\n'
    assert key(resources['module_path']) not in m.files
    assert b'file_management active' in m.files[key('/data/chaos/cube.status')]
    m=boot({key(resources['enabled_path']):b'1garbage'})
    m.tick(150);assert m.advance()==1_000_000
    assert m.files[key(resources['load_result'])]==b'io_error\n'
    assert key(resources['module_path']) not in m.files and not m.handles
    print(report['target_id']+': bundled default activation, Core manager, page-less toggle, independent stop, restored enable and persisted disable across restart passed; device validation pending.')


if __name__=='__main__':main()
