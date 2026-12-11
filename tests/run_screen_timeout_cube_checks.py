#!/usr/bin/env python3
"""Run actual timeout Cube/Core ARM images with modeled firmware UI and VFS."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import tomllib
from unicorn import UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_R1
from run_official_cube_checks import MultiCubeProbe
from run_n67_cube_checks import IntakeMachine
ROOT=Path(__file__).resolve().parents[1]


def verify(ap,build):
    report=json.loads((build/'build-report.json').read_text())
    assert hashlib.sha256(ap).hexdigest()==report['firmware_ap_sha256']
    packages=report['cube_intake']['packages']
    module=next(p for p in packages if p['id']=='screen_timeout')
    assert module['default_enabled'] and module['bundled_asset']=='cube-screen_timeout.cube'
    n67=report['device_id']=='n67'
    if n67:
        m=IntakeMachine(ap,module['module_path'])
        assert m.stage({'n67-stage1.bin':(build/'assets/n67-stage1.bin').read_bytes()},
                       (build/'assets/chaos_core.n67b').read_bytes())[0]==0
        m.phase='ui';m.owner(True);m.cpu.mem_write(0x20003000,b'R')
        assert m.call(m.words(m.driver+12)[0],0,0x20003000,1)==1
        assert m.advance()==1_000_000
    else:
        m=MultiCubeProbe(ap,packages);m.boot((build/'chaos_core.ko').read_bytes())
    m.worker_instruction_budget=60_000_000
    key=(lambda s:s) if n67 else (lambda s:s.encode())
    m.files[key(module['inbox'])]=(build/module['artifact']).read_bytes()
    assert m.advance()==1_000_000
    m.files[key(module['load_request'])]=b'1'
    assert m.advance()==1_000_000;m.tick(150);assert m.advance()==1_000_000
    assert m.files[key(module['load_result'])]==b'active\n'
    layout=[]
    if not n67:
        _,host,owner=m.lifecycle[-1]
        getter=m.words(host+52)[0]
        assert m.call(getter,owner)==0xfffffff3 # UI-owner guard from worker task.
        descriptor,=m.registrations
        render=m.words(descriptor+32)[0]
        def capture(cpu,address,size,data):
            ui=cpu.reg_read(UC_ARM_REG_R1)
            assert m.words(ui)[0]>=52
            layout[:]=[m.words(ui+48)[0],m.words(ui+8)[0]]
        m.cpu.hook_add(UC_HOOK_CODE,capture,begin=render&~1,end=render&~1)
    symbol=tomllib.loads((ROOT/'firmwares'/report['target_id']/'symbols/screen_timeout.toml').read_text())['symbol'][0]
    address=symbol['address'];effective=address-0xd4+0x1b8
    def set_ms(value):m.cpu.mem_write(address,struct.pack('<I',value))
    set_ms(5000);m.cpu.mem_write(effective,struct.pack('<I',600000))
    before=dict(m.files)
    root=m.mount(3);m.select('自动熄屏秒数')
    def under(handle):
        while handle in m.nodes:
            if handle==root:return True
            handle=m.nodes[handle]['parent']
        return False
    def label(title):
        node,=[node for handle,node in m.nodes.items() if node['text']==title and under(handle)]
        return node
    def back():
        button,=[handle for handle,node in m.nodes.items() if under(handle) and node['events'] and node.get('size')==(72,72)]
        m.click(button);m.tick(150)
    def reopen():back();m.select('自动熄屏秒数')
    assert label('5') and label('当前值')
    title=label('自动熄屏秒数')
    assert title['style'][7]==14 and title['style'][8]==35
    current=m.nodes[label('当前值')['parent']];custom=m.nodes[label('修改秒数')['parent']]
    assert current['size']==(324,112) and custom['size']==(324,106)
    assert current['style'][7]==custom['style'][7]==6
    assert current['style'][8]==12 and custom['style'][8]==136 # +80 fixed header = 92/216.
    assert not current['events'] and custom['events']
    assert m.files==before and bytes(m.cpu.mem_read(address,4))==struct.pack('<I',5000)
    assert bytes(m.cpu.mem_read(effective,4))==struct.pack('<I',600000)
    if not n67:
        assert m.call(layout[0],layout[1],14,6)==0xffffffea # outside render
        event=m.words(descriptor+36)[0]
        assert m.call(event,0,0)==0xffffffea
        assert bytes(m.cpu.mem_read(address,4))==struct.pack('<I',5000)
    for value,display in [(15999,'15'),(2147483647,'2147483'),(0,'不可用'),(0x80000000,'不可用')]:
        set_ms(value);reopen();assert label(display)
        assert bytes(m.cpu.mem_read(address,4))==struct.pack('<I',value) and m.files==before
    m.files[key(module['disable_request'])]=b'1'
    assert m.advance()==1_000_000;m.tick(150);assert m.advance()==1_000_000
    assert m.files[key(module['load_result'])]==b'disabled\n'
    assert bytes(m.cpu.mem_read(address,4))==struct.pack('<I',0x80000000)
    assert not any(node['text']=='当前值' and under(handle) for handle,node in m.nodes.items())
    print(report['target_id']+': timeout layout, read-only value, lease separation, numeric custom entry, reopen and stop passed')


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('ap',type=Path);p.add_argument('build',type=Path)
    args=p.parse_args();verify(args.ap.read_bytes(),args.build)
