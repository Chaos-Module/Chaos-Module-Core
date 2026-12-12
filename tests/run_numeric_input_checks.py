#!/usr/bin/env python3
"""Real Core/Cube ARM numeric editing; firmware hardware, GUI and VFS modeled."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import tomllib
from unicorn import UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_R0, UC_ARM_REG_PC, UC_ARM_REG_LR
from run_official_cube_checks import MultiCubeProbe
from run_motion_checks import N67MotionProbe

ROOT=Path(__file__).resolve().parents[1]


def verify(ap, build):
    report=json.loads((build/'build-report.json').read_text())
    assert hashlib.sha256(ap).hexdigest()==report['firmware_ap_sha256']
    packages=report['cube_intake']['packages']
    selected=[p for p in packages if p['id'] in ('keyboard','brightness','screen_timeout')]
    n67=report['device_id']=='n67'
    if n67:
        m=N67MotionProbe(ap,selected[0]['module_path'])
        m.regions={0,1,2,3}
        assert m.stage({'n67-stage1.bin':(build/'assets/n67-stage1.bin').read_bytes()},
                       (build/'assets/chaos_core.n67b').read_bytes())[0]==0
        m.phase='ui';m.owner(True);m.cpu.mem_write(0x20003000,b'R')
        assert m.call(m.words(m.driver+12)[0],0,0x20003000,1)==1
        assert m.advance()==1_000_000
    else:
        m=MultiCubeProbe(ap,packages);m.boot((build/'chaos_core.ko').read_bytes())
    m.worker_instruction_budget=300_000_000
    key=(lambda s:s) if n67 else (lambda s:s.encode())
    for p in selected:m.files[key(p['inbox'])]=(build/p['artifact']).read_bytes()
    assert m.advance()==1_000_000
    for p in selected:
        m.files[key(p['load_request'])]=b'1'
        assert m.advance()==1_000_000;m.tick(150);assert m.advance()==1_000_000
        assert m.files[key(p['load_result'])]==b'active\n'
    symbols={}
    for file in ('brightness','screen_timeout'):
        symbols.update({s['name']:s['address'] for s in tomllib.loads(
            (ROOT/'firmwares'/report['target_id']/'symbols'/(file+'.toml')).read_text())['symbol']})
    state=symbols['brightness_state'];timeout=symbols['screen_dimmer_timeout_ms']
    m.cpu.mem_write(state+28,struct.pack('<I',3));m.cpu.mem_write(state+16,struct.pack('<I',317))
    m.cpu.mem_write(state+4,b'\1');m.cpu.mem_write(timeout,struct.pack('<I',5000))
    writes=[]
    def hardware(cpu,address,size,data):
        value=cpu.reg_read(UC_ARM_REG_R0)
        if address==symbols['brightness_apply']&~1:
            writes.append(('nit',value));cpu.mem_write(state+16,struct.pack('<I',value))
        elif address==symbols['screen_dimmer_timeout_set']&~1:
            writes.append(('ms',value));cpu.mem_write(timeout,struct.pack('<I',value))
        else:return
        cpu.reg_write(UC_ARM_REG_PC,cpu.reg_read(UC_ARM_REG_LR))
    if n67:
        for name in ('brightness_apply','screen_dimmer_timeout_set'):
            m.functions.pop(symbols[name]&~1,None)
    m.cpu.hook_add(UC_HOOK_CODE,hardware)
    root=m.mount(3)
    def under(handle):
        while handle in m.nodes:
            if handle==root:return True
            handle=m.nodes[handle]['parent']
        return False
    def texts():return {n['text'].replace('\n','') for h,n in m.nodes.items() if under(h)}
    def tap(label):
        # A one-digit preview can equal a key's legend. Select only live
        # interactive parents, rather than the older probe's text-only match.
        button,=[n['parent'] for h,n in m.nodes.items() if under(h)
                 and n['text'].replace('\n','')==label and m.nodes[n['parent']]['events']]
        m.click(button);m.tick(150)
    m.select=tap
    def confirm():
        button,=[h for h,n in m.nodes.items() if under(h) and n['events']
                 and n.get('size')==(72,72) and n['style'].get(7)==258]
        m.click(button);m.tick(150);m.frame(4_000)
    def back():
        button,=[h for h,n in m.nodes.items() if under(h) and n['events'] and n.get('size')==(72,72) and n['style'].get(7)==6]
        m.click(button);m.tick(150);m.frame(4_000)
    def erase(count):
        for _ in range(count):
            button,=[h for h,n in m.nodes.items() if under(h) and n['events'] and n.get('size')==(106,63)
                     and n['style'].get(7)==224 and n['style'].get(8)==201]
            m.click(button);m.tick(150)
    def numeric():
        assert {'1','2','3','4','5','6','7','8','9','0','调整至'}<=texts()
        assert not {'EN','中','123','Q','拼音'} & texts()
        buttons=[n for h,n in m.nodes.items() if under(h) and n['events'] and n.get('size')==(106,63)]
        assert len(buttons)==10
        assert {(n['style'][7],n['style'][8]) for n in buttons}=={
            (6+109*c,67*r) for c in range(3) for r in range(3)} | {(224,201)}
        zero,=[n for h,n in m.nodes.items() if under(h) and n['events'] and n.get('size')==(215,63)]
        assert (zero['style'][7],zero['style'][8])==(6,201)
        assert not any('%' in t for t in texts())
        panel=m.nodes[next(h for h,n in m.nodes.items() if under(h) and n.get('size')==(336,271))]
        assert 430 < panel['style'][8] <= 480
        m.frame(4_000)
        assert panel['style'][8]==209
        assert any(n.get('size')==(324,112) for h,n in m.nodes.items() if under(h))
    m.select('亮度');m.select('自定义');numeric();erase(3)
    for digit in '888':m.select(digit)
    assert not writes
    confirm();assert writes==[('nit',888)] and '888nit' in texts()
    assert m.cpu.mem_read(state+4,1)==b'\1'
    m.select('自定义');erase(3);m.select('0');confirm()
    assert len(writes)==1 and '输入无效' in texts()
    m.select('自定义');erase(3);m.select('1');back()
    assert len(writes)==1 and '888nit' in texts()
    back();m.select('自动熄屏秒数');m.select('修改秒数');numeric();erase(1)
    for digit in '30':m.select(digit)
    confirm();assert writes[-1]==('ms',30000) and '30' in texts()
    m.select('修改秒数');erase(2)
    for digit in '2147484':m.select(digit)
    before=list(writes);confirm();assert writes==before and '输入无效' in texts()
    m.select('修改秒数');erase(2);m.select('9');back()
    assert writes==before and '30' in texts()
    # Disabling the provider while another module is editing cancels the
    # in-flight request; the caller's setting is preserved and UI returns.
    m.select('修改秒数')
    keyboard=next(p for p in selected if p['id']=='keyboard')
    m.files[key(keyboard['disable_request'])]=b'1'
    assert m.advance()==1_000_000;m.tick(150);assert m.advance()==1_000_000
    m.tick(150)
    m.frame(4_000)
    assert writes==before and '当前值' in texts() and '调整至' not in texts()
    m.select('修改秒数');assert '键盘不可用' in texts() and writes==before
    print(report['target_id']+': numeric grid geometry, cross-module return/apply, invalid/cancel, auto preservation and provider stop passed')


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('ap',type=Path);p.add_argument('build',type=Path)
    args=p.parse_args();verify(args.ap.read_bytes(),args.build)
