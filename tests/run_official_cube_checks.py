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
        del self.files[b'/data']
        self.directory_records = {}
        self.directories.add(b'/data/photos')
        self.managed=set()
        for package in packages:
            self.managed.update(package[key].encode() for key in
                ('stage','status_stage','module_stage','load_result_stage'))
        self.managed.update((CATALOG+b'.stage',SNAPSHOT+b'.stage',STATUS_REPLY+b'.stage',
                             b'/data/chaos/disable-touch-palm.cfg.tmp'))
    def open(self,pointer,flags):
        path=self.name(pointer)
        if flags==0x1c01:
            if path in self.files:return -20
            if path not in self.directories:return -2
            fd=next(fd for fd in range(3,40) if fd not in self.handles)
            children = sorted(child for child in self.directories | self.files.keys()
                              if child.rsplit(b'/', 1)[0] == path)
            self.directory_records[fd] = b''.join(
                struct.pack('<B97s', 4 if child in self.directories else 8, child.rsplit(b'/', 1)[1])
                for child in children)
            self.handles[fd]=(path,0);return fd
        return super().open(pointer,flags)
    def read(self, fd, target, length):
        if fd not in self.directory_records:
            return super().read(fd, target, length)
        assert length == 98
        path, offset = self.handles[fd]
        data = self.directory_records[fd][offset:offset + length]
        if data:
            self.cpu.mem_write(target, data)
        self.handles[fd] = (path, offset + len(data))
        return len(data)
    def close(self, fd):
        self.directory_records.pop(fd, None)
        return super().close(fd)
    def write(self,fd,source,length):
        path,offset=self.handles[fd]
        assert path in self.managed and offset==len(self.files[path]),path
        count=min(length,79)
        self.files[path]+=bytes(self.cpu.mem_read(source,count))
        self.handles[fd]=(path,offset+count)
        return count
    def on_activate(self,cpu,address,size,data):
        descriptor=next(d for d in self.registrations if self.words(d+20)[0]&~1==address)
        # Core always publishes the palm tail, so every module sees 36.
        self.expected_host_size=36
        return super().on_activate(cpu,address,size,data)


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
    if n67:
        m=IntakeMachine(ap,packages[0]['module_path'])
        m.cpu.mem_write(0x200B5EF8, b'\x01')  # firmware default: palm on
        assert m.stage({'n67-stage1.bin':(args.build/'assets/n67-stage1.bin').read_bytes()},
                       (args.build/'assets/chaos_core.n67b').read_bytes())[0]==0
        m.phase='ui';m.owner(True);m.cpu.mem_write(0x20003000,b'R')
        assert m.call(m.words(m.driver+12)[0],0,0x20003000,1)==1
        assert m.advance()==1_000_000
    else:
        verify_connect_pages(ap,packages[0],args.build)
        m=MultiCubeProbe(ap,packages)
        m.cpu.mem_write(0x2013F43A, b'\x01')  # firmware default: palm on
        m.boot((args.build/'chaos_core.ko').read_bytes())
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
    cover=next(item for item in packages if item['id']=='screen_cover')
    request(files,'load_request',b'active\n');request(resources,'load_request',b'active\n')
    request(cover,'load_request',b'active\n')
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

    # Screen cover shares the Tools page; one switch drives the host palm tail.
    m.mount(3)
    m.select('遮盖熄屏')
    assert '关闭遮盖熄屏' in names(), names()
    palm = 0x200B5EF8 if n67 else 0x2013F43A
    assert m.cpu.mem_read(palm,1)==b'\x01'
    m.select('关闭遮盖熄屏')
    assert m.cpu.mem_read(palm,1)==b'\x00'
    assert m.advance()==1_000_000
    assert m.files[key('/data/chaos/disable-touch-palm.cfg')]==b'\x01'

    def under_root(node, root):
        while node in m.nodes:
            if node == root:
                return True
            node = m.nodes[node]['parent']
        return False

    def tap_label(root, title, period=250):
        targets = [node['parent'] for handle, node in m.nodes.items()
                   if node['text'].replace('\n', '') == title and under_root(handle, root)
                   and m.nodes[node['parent']]['events']]
        assert len(targets) == 1, (title, names())
        m.click(targets[0])
        m.tick(period)

    pause(0)
    settings = m.mount(1)
    tap_label(settings, '模块管理')
    assert m.navigation[-1] & 0xffff == 7
    pause(1)
    management = m.mount(7)
    assert {'模块管理', '已启用'} <= names()
    resource_label = resources['name']
    tap_label(management, resource_label)
    tap_label(management, '停用并释放空间')
    assert '确认停用' in names()
    tap_label(management, '取消')
    assert '确认停用' not in names()
    assert m.advance() == 1_000_000 and key(resources['published']) in m.files

    tap_label(management, '停用并释放空间')
    pause(7)
    assert not any(timer[1] == 250 for timer in m.timers.values())
    resume(7)
    assert '确认停用' not in names()

    if not n67:
        m.fail_deactivate = True
        tap_label(management, '停用并释放空间')
        tap_label(management, '确认停用')
        assert m.advance() == 1_000_000
        m.tick(150)
        assert m.advance() == 1_000_000
        m.tick(250)
        assert '停用失败，可重试' in names()
        assert key(resources['published']) in m.files
        assert m.files[key(saved)] == b'preserve'
        m.fail_deactivate = False

    tap_label(management, '停用并释放空间')
    tap_label(management, '确认停用')
    assert '正在处理' in names()
    assert m.advance() == 1_000_000
    assert key(resources['disable_request']) not in m.files
    assert m.files[key(resources['load_result'])] == b'active\n'

    token = b'0123456789abcdef'
    put(resources['disable_request'], token + b'\n')
    if not n67:
        m.unlink_failures.add(key(resources['published']))
    m.tick(150)
    assert m.advance() == 1_000_000
    m.tick(250)
    if not n67:
        assert '正在回收部署空间' in names()
        assert key(resources['published']) in m.files and m.files[key(saved)] == b'preserve'
        m.unlink_failures.remove(key(resources['published']))
        assert m.advance() == 1_000_000
        m.tick(250)
    assert '未部署，可由手机投递' in {name.replace('\n', '') for name in names()}
    assert key(resources['published']) not in m.files and key(resources['module_path']) not in m.files
    assert m.files[key(saved)] == b'preserve'
    assert m.files[key(resources['disable_request'])] == token + b'\n'
    assert m.files[key(resources['load_result'])] == b'active\n'
    assert m.advance() == 1_000_000
    m.tick(150)
    assert m.advance() == 1_000_000
    assert m.files[key(resources['load_result'])] == token + b' disabled\n'
    assert b'file_management active' in m.files[key('/data/chaos/cube.status')]
    put(resources['inbox'], archives[resources['id']])
    assert m.advance() == 1_000_000
    request(resources, 'load_request', b'active\n')
    m.tick(250)
    assert '已启用' in names() and m.files[key(saved)] == b'preserve'

    m.directories.add(key('/data/chaos'))
    preview = key('/data/photos/note.txt')
    m.files[preview] = b'keep until confirmed'
    pause(7)
    browser = m.mount(3)

    def browser_tap(title):
        tap_label(browser, title, 150)

    def browser_back():
        button, = (handle for handle, node in m.nodes.items()
                   if node['events'] and node.get('size') == (72, 72) and under_root(handle, browser))
        m.click(button)
        m.tick(150)

    def browser_labels():
        return {node['text'].replace('\n', '') for handle, node in m.nodes.items()
                if node['text'] and under_root(handle, browser)}

    browser_tap('文件管理')
    browser_tap('刷新')
    browser_tap('chaos')
    assert not {'删除此目录', '新建目录'} & browser_labels()
    browser_tap('上一级')
    browser_tap('photos')
    browser_tap('删除此目录')
    assert '确认删除' in browser_labels() and preview in m.files
    browser_tap('确认删除')
    assert preview in m.files and '正在删除' in browser_labels(), browser_labels()
    assert m.advance() == 1_000_000
    m.tick(150)
    assert '目录非空，无法删除' in browser_labels() and preview in m.files, browser_labels()
    browser_back()
    browser_tap('note.txt')
    browser_tap('删除文件')
    browser_back()
    assert m.advance() == 1_000_000 and preview in m.files
    m.tick(150)

    browser_tap('删除文件')
    browser_tap('确认删除')
    original = m.files.pop(preview)
    m.directories.add(preview)
    assert m.advance() == 1_000_000
    m.tick(150)
    assert '条目已变更，请刷新' in browser_labels() and preview in m.directories, browser_labels()
    m.directories.remove(preview)
    m.files[preview] = original
    browser_back()
    browser_tap('删除文件')
    browser_tap('确认删除')
    assert m.files[preview] == original
    assert m.advance() == 1_000_000
    m.tick(150)
    assert '已删除' in browser_labels() and preview not in m.files
    browser_back()
    browser_back()
    assert 'note.txt' not in browser_labels() and '空目录' in browser_labels(), browser_labels()
    browser_tap('删除此目录')
    browser_tap('确认删除')
    assert m.advance() == 1_000_000
    m.tick(150)
    assert '已删除' in browser_labels() and key('/data/photos') not in m.directories
    browser_back()
    assert '/data' in browser_labels() and 'photos' not in browser_labels()

    browser_tap('新建目录')
    assert not any(node['text'] == '确定' and under_root(handle, browser)
                   and m.nodes[node['parent']]['events'] for handle, node in m.nodes.items())
    browser_tap('q')
    browser_back()
    assert m.advance() == 1_000_000 and key('/data/q') not in m.directories
    m.tick(150)

    existing = key('/data/A-2')
    m.files[existing] = b'keep existing file'
    browser_tap('新建目录')
    for value in ('大写', 'A', '123', '-', '2', '确定'):
        browser_tap(value)
    assert '正在创建' in browser_labels() and m.files[existing] == b'keep existing file'
    assert m.advance() == 1_000_000
    m.tick(150)
    assert '同名条目已存在' in browser_labels() and existing not in m.directories
    assert m.files[existing] == b'keep existing file'

    browser_tap('修改名称')
    for value in ('退格', '3', '确定'):
        browser_tap(value)
    created = key('/data/A-3')
    assert created not in m.directories
    assert m.advance() == 1_000_000
    m.tick(150)
    assert '目录已创建' in browser_labels() and created in m.directories
    browser_back()
    browser_tap('A-3')
    assert '/data/A-3' in browser_labels() and '空目录' in browser_labels()
    assert not m.handles
    print(report['target_id']+': official modules, watch management, file removal and named directory creation passed.')


if __name__=='__main__':main()
