#!/usr/bin/env python3
"""Run actual compiled Core directory refresh and manual file/package imports.
Firmware VFS/GUI/scheduling are models. P67 runs its original native loader;
N67 runs compiled stages/materializer. No device pass is implied.
"""
import argparse
import hashlib
import json
from pathlib import Path
import struct

from run_n67_module_checks import ModuleMachine,ROOT,build_bundle,build_runtime
from run_p67_gallery_checks import Gallery


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ap',type=Path);parser.add_argument('output',type=Path)
    args=parser.parse_args()
    report=json.loads((args.output/'build-report.json').read_text())
    target=report['target_id'];ap=args.ap.read_bytes()
    assert hashlib.sha256(ap).hexdigest()==report['firmware_ap_sha256']
    n67=target.startswith('n67')
    if n67:
        m=ModuleMachine(ap)
        resources,_=build_runtime(ROOT/'build'/target/'loader')
        bundle,_=build_bundle((args.output/'chaos_core.elf').read_bytes(),'chaos_n67_load')
        assert m.stage(resources,bundle)[0]==0
        m.phase='ui';m.cpu.mem_write(0x20003000,b'R')
        assert m.call(m.words(m.driver+12)[0],0,0x20003000,1)==1
        m.advance()
    else:
        m=Gallery(ap)
        m.files[b'/data']=b''.join(struct.pack('<B97s',kind,name) for kind,name in
            [(4,b'.'),(4,b'..'),(4,b'photos'),(8,b'notes.txt')])
        m.boot((args.output/'chaos_core.ko').read_bytes())
    # The FileManagement page increases the hashed payload. Bound execution
    # proportionally to bytes instead of the older preview-only 3M budget.
    largest=max(module['size_bytes'] for module in report['module_delivery']['modules'])
    m.worker_instruction_budget=max(10_000_000,largest*1000)
    def key(path):return path if n67 else path.encode()
    def put(path,body):m.files[key(path)]=body
    def delete(path):m.files.pop(key(path),None)
    def names():return [node['text'] for node in m.nodes.values() if node['text']]
    mounted=False
    def enter():
        nonlocal mounted
        if mounted:m.pause(4)
        root=m.mount(4);mounted=True
        assert '正在读取插件…' in names()
        m.settle()
        assert '正在读取插件…' not in names()
        return root
    enter();assert '暂无插件' in names()
    # Unknown files must be discoverable, but never executable without approval.
    unknown='/data/chaos/plugin/example-module/module.elf'
    put(unknown,b'not approved');enter()
    assert 'example-module' in names() and '未启用' in names()
    node=next(n for n in m.nodes.values() if n['text']=='example-module')
    m.click(node['parent'])
    assert '开启' in names() and '进入插件页面' in names()
    switch=next(n['parent'] for n in m.nodes.values() if n['text']=='开启')
    track=next(n for n in m.nodes.values() if n['parent']==switch and n.get('size')==(76,46))
    assert track['style'][32]&0xffffff==0x3a3a3c
    m.click(switch)
    assert any('缺少插件校验信息' in text for text in names())
    delete(unknown);enter();assert '暂无插件' in names()
    module=next(x for x in report['module_delivery']['modules'] if x['id']=='file_management')
    path=module['path'];package=path.removesuffix('module.elf')+'module.chaos-module'
    payload=(args.output/module['artifact']).read_bytes()
    assert path=='/data/chaos/plugin/file_management/module.elf'
    put(path,payload[:-1]);enter();assert any('校验失败' in text for text in names())
    # A file may change after discovery. Clicking must recheck the copy before
    # entering native code, never rely on the previous ready-state snapshot.
    put(path,payload);enter();assert any('未启用' in text for text in names())
    card=next(n['parent'] for n in m.nodes.values() if n['text']=='file_management')
    m.click(card)
    put(path,payload[:-1]);m.click(next(n['parent'] for n in m.nodes.values() if n['text']=='开启'));m.settle()
    assert any('校验失败' in text for text in names())
    assert not any('已启用' in text for text in names())
    delete(path)
    for damaged in (b'CHM1',b'BAD!'+bytes(4),b'CHM1'+struct.pack('<I',4097)+b'x'):
        put(package,damaged);enter();assert any('校验失败' in text for text in names())
    metadata={**module,'target_id':target,'ap_sha256':report['firmware_ap_sha256']}
    manifest=json.dumps(metadata).encode()
    packed=b'CHM1'+struct.pack('<I',len(manifest))+manifest+payload
    # Match the screenshot: folder uses a hyphen but embedded SDK ID stays
    # file_management. Identity must come from approved bytes, not the folder.
    canonical=path
    delete(package)
    path='/data/chaos/plugin/example-module/module.elf'
    package=path.removesuffix('module.elf')+'module.chaos-module'
    put(package,packed);enter()
    assert 'example-module' in names() and any('未启用' in text or '可重试' in text for text in names())
    # Two folders with one approved identity must both be non-executable.
    put(canonical,payload);enter()
    assert len([text for text in names() if '重复插件' in text])==2
    for title in ('example-module','file_management'):
        node=next(n for n in m.nodes.values() if n['text']==title)
        m.click(node['parent'])
        assert any('同一插件有多份' in text for text in names())
        enter()
    delete(canonical);enter()
    assert 'example-module' in names() and any('未启用' in text or '可重试' in text for text in names())
    card=next(n['parent'] for n in m.nodes.values() if n['text']=='example-module')
    m.click(card)
    assert 'File Management' in names() and any('作者:未提供' in text for text in names())
    switch=next(n['parent'] for n in m.nodes.values() if n['text']=='开启')
    assert m.nodes[switch]['size']==(324,106) and m.nodes[switch]['style'][8]==6
    track=next(n for n in m.nodes.values() if n['parent']==switch and n.get('size')==(76,46))
    assert (track['style'][7],track['style'][8])==(228,30)
    m.click(switch);m.settle()
    assert '此插件没有独立页面' not in names()
    switch=next(n['parent'] for n in m.nodes.values() if n['text']=='开启')
    track=next(n for n in m.nodes.values() if n['parent']==switch and n.get('size')==(76,46))
    assert track['style'][32]&0xffffff==0x2478f5
    page=next(n['parent'] for n in m.nodes.values() if n['text']=='进入插件页面')
    assert m.nodes[page]['events']
    m.click(page)
    assert '文件管理' in names() and any('/data' in text for text in names()), names()
    assert '刷新' in names() and any('photos' in text for text in names()), names()
    back=next(p for p,n in m.nodes.items() if n['events'] and n.get('size')==(72,72))
    m.click(back);m.settle()
    assert '开启' in names() and '进入插件页面' in names()
    switch=next(n['parent'] for n in m.nodes.values() if n['text']=='开启')
    if not n67:
        m.watch_deactivation(b'file_management');m.fail_deactivate=True
        m.click(switch);m.settle()
        assert '停用失败，请重试' in names()
        assert m.files[key(path)]==payload
        switch=next(n['parent'] for n in m.nodes.values() if n['text']=='开启')
        track=next(n for n in m.nodes.values() if n['parent']==switch and n.get('size')==(76,46))
        assert track['style'][32]&0xffffff==0x2478f5
        m.fail_deactivate=False
    # UI off preserves both formats, and the same resident code can enable again.
    m.click(switch);m.settle()
    assert m.files[key(path)]==payload and m.files[key(package)]==packed
    switch=next(n['parent'] for n in m.nodes.values() if n['text']=='开启')
    track=next(n for n in m.nodes.values() if n['parent']==switch and n.get('size')==(76,46))
    assert track['style'][32]&0xffffff==0x3a3a3c
    m.click(switch);m.settle()
    enter()
    assert any('已启用' in text for text in names())
    assert m.files[key(path)]==payload and m.files[key(package)]==packed
    # Both formats may coexist. A damaged ELF must not be hidden by falling
    # back to a valid package; replacing it is picked up on the next entry.
    put(path,b'broken');enter();assert any('校验失败' in text for text in names())
    put(path,payload);enter();assert any('已启用' in text for text in names())
    delete(path);delete(package);enter();assert '文件管理' not in names()
    # Refresh must not run callbacks after leaving the page.
    put(path,payload);m.pause(4);m.mount(4);m.pause(4)
    assert '正在读取插件…' not in names()
    m.settle();assert '文件管理' not in names()
    enter();assert '文件管理' in names()
    delete(path)
    m.scan_error=True;enter();assert '读取插件目录失败' in names()
    m.scan_error=False;enter();assert '暂无插件' in names()
    # Disable must address the imported folder too, not the canonical ID path.
    put(path,payload);enter()
    if n67:m.request(99,'disable','file_management','disabled')
    else:m.expect_result(99,b'disable',b'file_management',b'disabled')
    assert key(path) not in m.files
    # Ignore invalid/traversing names, unrelated files and incomplete uploads.
    for folder in ('../escape','bad.name','-bad','_bad'):
        put('/data/chaos/plugin/'+folder+'/module.elf',payload)
    put('/data/chaos/plugin/uploading/module.elf.incoming',payload)
    enter();assert '暂无插件' in names()
    for folder in ('../escape','bad.name','-bad','_bad'):
        delete('/data/chaos/plugin/'+folder+'/module.elf')
    for index in range(65):put(f'/data/chaos/plugin/sample_{index:02}/module.elf',b'unknown')
    enter()
    assert len([text for text in names() if text.startswith('sample_')])==64
    assert '仅显示前64个插件' in names()
    assert not m.handles
    print(f'{target}: entry-triggered refresh, add/remove/replace, direct CHM1 import, ELF priority, refusal states, stale-page/error/recovery/bounds passed.')


if __name__=='__main__':main()
