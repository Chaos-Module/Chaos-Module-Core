#!/usr/bin/env python3
"""Run real P67/N67 keyboard and Core ARM images; firmware UI/VFS are modeled."""
import argparse,hashlib,json
from pathlib import Path
from run_official_cube_checks import MultiCubeProbe
from run_n67_cube_checks import IntakeMachine


def verify(ap,build):
    report=json.loads((build/'build-report.json').read_text())
    assert hashlib.sha256(ap).hexdigest()==report['firmware_ap_sha256']
    packages=report['cube_intake']['packages']
    item=next(p for p in packages if p['id']=='keyboard')
    assert item['default_enabled'] and item['bundled_asset']=='cube-keyboard.cube'
    n67=report['device_id']=='n67'
    if n67:
        m=IntakeMachine(ap,item['module_path'])
        assert m.stage({'n67-stage1.bin':(build/'assets/n67-stage1.bin').read_bytes()},
                       (build/'assets/chaos_core.n67b').read_bytes())[0]==0
        m.phase='ui';m.owner(True);m.cpu.mem_write(0x20003000,b'R')
        assert m.call(m.words(m.driver+12)[0],0,0x20003000,1)==1
        assert m.advance()==1_000_000
    else:
        m=MultiCubeProbe(ap,packages);m.boot((build/'chaos_core.ko').read_bytes())
    m.worker_instruction_budget=300_000_000
    key=(lambda x:x) if n67 else (lambda x:x.encode())
    m.files[key(item['inbox'])]=(build/item['artifact']).read_bytes()
    assert m.advance()==1_000_000
    m.files[key(item['load_request'])]=b'1'
    assert m.advance()==1_000_000;m.tick(150);assert m.advance()==1_000_000
    assert m.files[key(item['load_result'])]==b'active\n'
    root=m.mount(3)
    def under(handle,root):
        while handle in m.nodes:
            if handle==root:return True
            handle=m.nodes[handle]['parent']
        return False
    def labels(root):return {n['text'] for h,n in m.nodes.items() if under(h,root) and n['text']}
    assert '键盘' not in labels(root),labels(root)
    manager=m.mount(7);m.select('键盘');m.tick(250)
    assert '进入模块' in labels(manager),labels(manager)
    m.select('进入模块')
    root=m.mount(3) # native activity transition is modeled explicitly.
    assert '测试' in labels(root) and '请输入' not in labels(root)
    m.select('测试');m.tick(150)
    assert '请输入' in labels(root),labels(root)
    def viewport(size):
        values=[h for h,n in m.nodes.items() if under(h,root) and n.get('size')==size and n.get('scroll_dir')==3]
        assert len(values)==1,(size,values)
        return values[0]
    def assert_scroll(size,x):assert m.nodes[viewport(size)].get('scroll_x',0)==x
    m.nodes[viewport((324,133))]['scroll_x']=176
    for letter in 'NI':
        m.select(letter);assert_scroll((324,133),176)
    m.nodes[viewport((218,43))]['scroll_x']=80
    for letter in 'HAO':
        m.select(letter);assert_scroll((324,133),176);assert_scroll((218,43),80)
    assert 'nihao' in labels(root) and '你好' in labels(root)
    m.select('你好');assert '你好' in labels(root);assert_scroll((324,133),176)
    for letter in 'SHI':m.select(letter)
    m.select('下一组候选');assert_scroll((324,133),176)
    m.select('上一组候选');assert_scroll((324,133),176)
    # Backspace clears composition first and then one complete Chinese scalar.
    for _ in range(4):
        targets=[h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(47,47)
                 and n['style'].get(7)==283 and n['style'].get(8)==6 and n['events']]
        assert len(targets)==1;m.click(targets[0]);m.tick(150);assert_scroll((324,133),176)
    assert '你' in labels(root) and '你好' not in labels(root)
    # Cancel this test and start a clean generation; no spelling/candidate leaks.
    back,=[h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(72,72) and n['events']]
    m.click(back);m.tick(150);m.select('测试');m.tick(150)
    assert 'nihao' not in labels(root) and 'shi' not in labels(root)
    m.select('输入方式') # Chinese -> English.
    m.nodes[viewport((324,133))]['scroll_x']=176
    if n67:
        assert 0x3c600000+26*64 in {n['style'].get(87) for h,n in m.nodes.items() if under(h,root)}
    def keycap(x,y,viewport=False):
        candidates=[h for h,n in m.nodes.items() if under(h,root) and n['events'] and n.get('size')==(47,47)
                    and n['style'].get(7)==x and n['style'].get(8)==y]
        if viewport:
            candidates=[h for h in candidates if m.nodes[m.nodes[h]['parent']].get('size') in [(500,133),(600,133)]]
        assert len(candidates)==1,(x,y,candidates)
        m.click(candidates[0]);m.tick(150)
    m.select('Q');assert_scroll((324,133),176);m.select('W');assert_scroll((324,133),176)
    assert 'qw' in labels(root)
    # Caps, space, Unicode symbols and whole-codepoint backspace.
    shift,=[h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(109,47) and n['style'].get(7)==57]
    m.click(shift);m.tick(150);assert_scroll((324,133),176);m.select('E');assert_scroll((324,133),176)
    assert 'qwE' in labels(root)
    keycap(402,86,True)
    assert 'qwE ' in labels(root)
    m.select('123');m.nodes[viewport((324,133))]['scroll_x']=240
    m.select('“');m.select('。');assert_scroll((324,133),240)
    assert 'qwE “。' in labels(root)
    backspace,=[h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(160,47) and n['style'].get(7)==170]
    m.click(backspace);m.tick(150);assert_scroll((324,133),240)
    assert 'qwE “' in labels(root)
    english,=[h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(160,47) and n['style'].get(7)==6]
    m.click(english);m.tick(150);assert_scroll((324,133),176)
    keycap(6,6)
    assert '测试' in labels(root) and 'qwE “' in labels(root)
    m.select('测试');m.tick(150)
    m.select('输入方式');m.select('R')
    # Header back cancels edits and restores prior accepted test value.
    back,=[h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(72,72) and n['events']]
    m.click(back);m.tick(150)
    assert '测试' in labels(root) and 'qwE “' in labels(root) and 'qwE “r' not in labels(root)
    m.select('测试');m.tick(150)
    m.files[key(item['disable_request'])]=b'1'
    assert m.advance()==1_000_000;m.tick(150);assert m.advance()==1_000_000
    assert m.files[key(item['load_result'])]==b'disabled\n'
    assert '请输入' not in labels(root) and '123' not in labels(root)
    print(report['target_id']+': Chinese phrases/candidate pages, generation cancellation, retained letter/symbol/candidate scroll, Latin input and stop passed')


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('ap',type=Path);p.add_argument('build',type=Path)
    a=p.parse_args();verify(a.ap.read_bytes(),a.build)
