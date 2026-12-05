#!/usr/bin/env python3
"""Run the all-module Core and real ARM Cube images together. VFS/UI/tasks are
models; P67 uses its exact firmware loader, N67 its real materializer.
"""
import argparse
import hashlib
import json
from pathlib import Path
import struct

from run_p67_cube_intake_checks import CubeUiProbe,CATALOG,SNAPSHOT,STATUS_REPLY,verify_connect_pages
from run_n67_cube_checks import IntakeMachine


class MultiCubeProbe(CubeUiProbe):
    def __init__(self,ap,packages):
        super().__init__(ap,packages[0])
        self.managed=set()
        for package in packages:
            self.managed.update(package[key].encode() for key in
                ('stage','status_stage','module_stage','load_result_stage'))
        self.managed.update((CATALOG+b'.stage',SNAPSHOT+b'.stage',STATUS_REPLY+b'.stage'))
    def open(self,pointer,flags):
        path=self.name(pointer)
        if flags==0x1c01:
            if path in self.files:return -20
            if path not in self.directories:return -2
            fd=next(fd for fd in range(3,40) if fd not in self.handles)
            self.handles[fd]=(path,0);return fd
        return super().open(pointer,flags)
    def write(self,fd,source,length):
        path,offset=self.handles[fd]
        assert path in self.managed and offset==len(self.files[path]),path
        count=min(length,79)
        self.files[path]+=bytes(self.cpu.mem_read(source,count))
        self.handles[fd]=(path,offset+count)
        return count
    def on_activate(self,cpu,address,size,data):
        descriptor=next(d for d in self.registrations if self.words(d+20)[0]&~1==address)
        self.expected_host_size=28 if self.words(descriptor+16)[0]&(1<<30) else 20
        return super().on_activate(cpu,address,size,data)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ap',type=Path);parser.add_argument('build',type=Path)
    args=parser.parse_args()
    report=json.loads((args.build/'build-report.json').read_text())
    ap=args.ap.read_bytes();assert hashlib.sha256(ap).hexdigest()==report['firmware_ap_sha256']
    packages=report['cube_intake']['packages']
    assert {item['id'] for item in packages}=={'file_management','resource_monitor'}
    archives={item['id']:(args.build/item['artifact']).read_bytes() for item in packages}
    for item in packages:assert hashlib.sha256(archives[item['id']]).hexdigest()==item['package_sha256']
    n67=report['device_id']=='n67'
    if n67:
        m=IntakeMachine(ap,packages[0]['module_path'])
        assert m.stage({'n67-stage1.bin':(args.build/'assets/n67-stage1.bin').read_bytes()},
                       (args.build/'assets/chaos_core.n67b').read_bytes())[0]==0
        m.phase='ui';m.owner(True);m.cpu.mem_write(0x20003000,b'R')
        assert m.call(m.words(m.driver+12)[0],0,0x20003000,1)==1
        assert m.advance()==1_000_000
    else:
        verify_connect_pages(ap,packages[0],args.build)
        m=MultiCubeProbe(ap,packages);m.boot((args.build/'chaos_core.ko').read_bytes())
        m.files[b'/data']=struct.pack('<B97s',4,b'photos')
    m.worker_instruction_budget=60_000_000
    def key(text):return text if n67 else text.encode()
    def names():return {node['text'] for node in m.nodes.values() if node['text']}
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
        if n67:m.phase='ui';m.owner(True)
        else:m.ui_phase=True
        m.call(m.words(m.pages[ident]+(76 if n67 else 80))[0],m.pages[ident])
    for path,body in {'/proc/cpuload':b'67.5%\n','/proc/meminfo':b'Umem: 16384 2048 14336 1024 2 1\n',
                      '/proc/fs/usage':b'littlefs 128M 48M 80M /data\n'}.items():put(path,body)
    m.mount(0)
    assert 'CPU占用' not in names()
    for item in packages:
        assert item['id'].encode() in m.files[key('/data/chaos/cube.catalog')]
        put(item['inbox'],archives[item['id']])
    assert m.advance()==1_000_000
    for item in packages:assert m.files[key(item['status'])]==b'verified\n'
    files=next(item for item in packages if item['id']=='file_management')
    resources=next(item for item in packages if item['id']=='resource_monitor')
    request(files,'load_request',b'active\n');request(resources,'load_request',b'active\n')
    m.tick(1000)
    assert {'CPU占用','内存占用','存储占用','67.5%'}<=names(),names()
    saved=resources['settings_directory']+'/fixture';put(saved,b'preserve')
    pause(0);m.mount(3);m.select('文件管理')
    assert {'文件管理','当前路径','刷新'}<=names(),names()
    request(resources,'disable_request',b'disabled\n')
    assert '当前路径' in names() # stopping the sampler does not close another module's page
    assert m.files[key(saved)]==b'preserve'
    pause(3);resume(0)
    assert 'CPU占用' not in names()
    assert b'file_management active' in m.files[key('/data/chaos/cube.status')]
    put(resources['inbox'],archives[resources['id']]);assert m.advance()==1_000_000
    request(resources,'load_request',b'active\n');m.tick(1000)
    assert '67.5%' in names() and m.files[key(saved)]==b'preserve'
    assert not m.handles
    print(report['target_id']+': all-module catalog, independent native loads, home registration, file page, stop isolation and retransmission passed; device validation pending.')


if __name__=='__main__':main()
