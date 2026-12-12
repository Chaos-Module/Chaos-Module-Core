#!/usr/bin/env python3
"""Run real P67/N67 keyboard and Core ARM images; firmware UI/VFS are modeled."""
import argparse,hashlib,json
from pathlib import Path
from run_official_cube_checks import MultiCubeProbe
from run_motion_checks import N67MotionProbe


def verify(ap,build):
    report=json.loads((build/'build-report.json').read_text())
    assert hashlib.sha256(ap).hexdigest()==report['firmware_ap_sha256']
    packages=report['cube_intake']['packages']
    item=next(p for p in packages if p['id']=='keyboard')
    assert item['default_enabled'] and item['bundled_asset']=='cube-keyboard.cube'
    n67=report['device_id']=='n67'
    if n67:
        m=N67MotionProbe(ap,item['module_path'])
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
    app=m.mount(0)

    def visible(handle):
        while handle in m.nodes:
            if m.nodes[handle]['flags'] & 1:return False
            if handle==app:return True
            handle=m.nodes[handle]['parent']
        return False

    def visible_row(title):
        row, = (n['parent'] for h,n in m.nodes.items()
                if n['text']==title and visible(h) and m.nodes[n['parent']]['events'])
        return row

    def header_button(x):
        button, = (h for h,n in m.nodes.items() if visible(h) and n['events']
                   and n.get('size')==(72,72) and n['style'].get(7)==x)
        return button

    def tap(target):
        m.click(target)
        m.frame()

    def route_of(row):
        while m.nodes[row]['parent'] != app:
            row = m.nodes[row]['parent']
        return row

    tap(header_button(258));m.frame(4_000)
    tap(visible_row('模块管理'));m.frame(4_000)
    tap(visible_row('键盘'));m.frame(4_000)
    manager = route_of(visible_row('进入插件页面'))
    assert '模块管理' in labels(manager) and '进入插件页面' in labels(manager),labels(manager)
    assert '启用 版本号: '+item['version'] in labels(manager)
    for title,color,y in [('进入插件页面',0xFF2478F5,240),('删除模块',0xFFF52427,354)]:
        legend,=[n for h,n in m.nodes.items() if under(h,manager) and n['text']==title]
        card=m.nodes[legend['parent']]
        assert card['size']==(324,106) and card['style'][32]==color
        assert (card['style'][7],card['style'][8],card['style'][11])==(6,y+80,36)
        assert card['events']
    entry = visible_row('进入插件页面')
    tap(entry)
    tools = route_of(visible_row('测试'))
    assert m.nodes[tools]['style'][7] == 336
    m.frame(64)
    assert 0 < m.nodes[tools]['style'][7] < 336
    m.frame(4_000)
    assert m.nodes[tools]['style'][7] == 0
    tap(header_button(6))
    m.frame(64)
    assert 0 < m.nodes[tools]['style'][7] < 336
    m.frame(4_000)
    assert tools not in m.nodes and visible_row('进入插件页面') == entry
    tap(entry);m.frame(4_000)
    root = route_of(visible_row('测试'))
    assert '测试' in labels(root) and '请输入' not in labels(root)
    test_row, = (n['parent'] for h, n in m.nodes.items() if under(h, root) and n['text'] == '测试')
    m.click(test_row)
    assert '请输入拼音' not in labels(root)
    m.frame()
    assert '请输入拼音' in labels(root),labels(root)
    def viewport(size):
        values=[h for h,n in m.nodes.items() if under(h,root) and n.get('size')==size and n.get('scroll_dir')==3]
        assert len(values)==1,(size,values)
        return values[0]
    def assert_scroll(size,x):assert m.nodes[viewport(size)].get('scroll_x',0)==x
    def keyboard_panel():
        return next(n for h,n in m.nodes.items() if under(h,root) and n.get('size')==(336,196))
    editor, = (h for h,n in m.nodes.items() if under(h,root)
               and n['parent']==keyboard_panel()['parent'] and n.get('size')==(336,204)
               and n.get('scroll_dir') is None and n['style'].get(33)==144)
    assert m.nodes[editor]['style'][8] == 80
    start_y=keyboard_panel()['style'][8]
    assert start_y == 480
    m.nodes[viewport((324,133))]['scroll_x']=176
    # Real callback bursts without ticking the repaint timer used to lose IHAO.
    def key_target(letter):
        nodes=[n['parent'] for h,n in m.nodes.items() if under(h,root) and n['text']==letter and m.nodes[n['parent']]['events']]
        assert len(nodes)==1
        return nodes[0]
    def raw_key(letter):
        m.click(key_target(letter))
    letter = key_target('N')
    fill, = (h for h, n in m.nodes.items() if n['parent'] == letter and n.get('size') == (43,43))
    base_color = m.nodes[fill]['style'][32]
    m.event(letter, 1)
    assert m.nodes[fill]['style'][32] != base_color
    assert m.nodes[letter]['size'] == (47,47)
    m.event(letter, 3)
    m.frame(200)
    assert 284 < keyboard_panel()['style'][8] < start_y
    assert m.nodes[editor]['style'][33] < 144
    assert m.nodes[fill]['style'][32] == base_color
    assert '拼音: n' not in labels(root)
    raw_key('N')
    assert '拼音: n' not in labels(root)
    m.frame()
    assert '拼音: n' in labels(root)
    m.frame(4_000)
    assert keyboard_panel()['style'][8] == 284 and editor not in m.nodes
    for letter in 'I':raw_key(letter)
    m.frame();assert_scroll((324,133),176)
    m.nodes[viewport((167,43))]['scroll_x']=80
    for letter in 'HAO':raw_key(letter)
    # The still-visible ni candidate must not select index zero from new nihao.
    stale,=[n['parent'] for h,n in m.nodes.items() if under(h,root) and n['text']=='你' and m.nodes[n['parent']]['events']]
    m.click(stale)
    m.frame();assert_scroll((324,133),176);assert_scroll((167,43),80)
    assert '拼音: nihao' in labels(root) and '你好' in labels(root)
    preedit,=[n for h,n in m.nodes.items() if under(h,root) and n['text']=='拼音: nihao']
    panel=m.nodes[preedit['parent']]
    assert panel['style'][8]+panel['size'][1]<=284 # native viewport visibility.
    assert '输入方式' not in labels(root)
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
    m.click(back);m.frame();m.frame(4_000);m.select('测试');m.frame()
    assert 'nihao' not in labels(root) and 'shi' not in labels(root)
    m.select('EN') # Chinese -> English.
    m.nodes[viewport((324,133))]['scroll_x']=176
    language,=[n for h,n in m.nodes.items() if under(h,root) and n['text']=='中']
    button=m.nodes[language['parent']]
    assert button['size']==(47,47) and button['style'][7]==57 and button['style'][8]==6
    m.select('中');m.select('EN') # direct Chinese/English, no symbol cycle.
    assert_scroll((324,133),176)
    if n67:
        assert 0x3c600000+26*64 in {n['style'].get(87) for h,n in m.nodes.items() if under(h,root)}
    def keycap(x,y,viewport=False):
        candidates=[h for h,n in m.nodes.items() if under(h,root) and n['events'] and n.get('size')==(47,47)
                    and n['style'].get(7)==x and n['style'].get(8)==y]
        if viewport:
            candidates=[h for h in candidates if m.nodes[m.nodes[h]['parent']].get('size') in [(500,133),(600,133)]]
        assert len(candidates)==1,(x,y,candidates)
        m.click(candidates[0]);m.tick(150)
    for letter in 'QW':raw_key(letter)
    m.tick(150);assert_scroll((324,133),176)
    assert 'qw' in labels(root)
    # Caps, space, Unicode symbols and whole-codepoint backspace.
    shift,=[h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(83,47) and n['style'].get(7)==108]
    m.click(shift);m.tick(150);assert_scroll((324,133),176);m.select('E');assert_scroll((324,133),176)
    assert 'qwE' in labels(root)
    keycap(402,86,True)
    assert 'qwE ' in labels(root)
    m.select('123');m.nodes[viewport((324,133))]['scroll_x']=240
    m.select('“');m.select('。');assert_scroll((324,133),240)
    assert 'qwE “。' in labels(root)
    backspace,=[h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(47,47) and n['style'].get(7)==283]
    m.click(backspace);m.tick(150);assert_scroll((324,133),240)
    assert 'qwE “' in labels(root)
    english,=[h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(171,47) and n['style'].get(7)==108]
    m.click(english);m.tick(150);assert_scroll((324,133),176)
    m.frame(4_000)
    keycap(6,6)
    caller, = (h for h,n in m.nodes.items() if under(h,root) and n['text']=='测试')
    assert not visible(caller)
    m.frame(64)
    assert 310 < keyboard_panel()['style'][8] < 480
    m.frame(128)
    assert 420 < keyboard_panel()['style'][8] < 480
    assert visible(caller)
    m.frame(4_000)
    assert '测试' in labels(root) and 'qwE “' in labels(root)
    m.select('测试');m.tick(150)
    m.select('EN');m.select('R')
    # Header back cancels edits and restores prior accepted test value.
    back,=[h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(72,72) and n['events']]
    m.click(back);m.tick(150);m.frame(4_000)
    assert '测试' in labels(root) and 'qwE “' in labels(root) and 'qwE “r' not in labels(root)
    tap(visible_row('数字测试'))
    numeric, = (h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(336,218))
    numeric_editor, = (h for h,n in m.nodes.items() if n['parent']==m.nodes[numeric]['parent']
                       and n.get('size')==(336,182) and n['style'].get(33)==144)
    assert m.nodes[numeric]['style'][8] == 480
    m.frame(112)
    assert 262 < m.nodes[numeric]['style'][8] < 480
    assert m.nodes[numeric_editor]['style'][33] < 144
    m.frame(4_000)
    assert m.nodes[numeric]['style'][8] == 262 and numeric_editor not in m.nodes
    tap(header_button(6))
    m.frame(160)
    assert 262 < m.nodes[numeric]['style'][8] < 480 and visible_row('数字测试')
    m.frame(4_000)
    assert '数字测试' in labels(root) and numeric not in m.nodes

    # Pause during dismissal after a second Back. Neither the retired editor
    # nor the pending return may run after the page resumes.
    tap(visible_row('数字测试'));m.frame(4_000)
    panel, = (h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(336,218))
    back = header_button(6)
    tap(back);m.frame(96)
    m.click(back)
    motion_timer, = ((handle, timer[0]) for handle,timer in m.timers.items() if timer[1]==16)
    page = m.pages[0]
    if n67:
        m.phase='ui'
        m.owner(True)
    else:
        m.ui_phase=True
    m.call(m.words(page+(88 if n67 else 92))[0],page)
    assert panel not in m.nodes and motion_timer[0] not in m.timers
    caller_row = visible_row('数字测试')
    m.call(motion_timer[1],motion_timer[0])
    m.call(m.words(page+(76 if n67 else 80))[0],page)
    m.frame(4_000)
    assert visible_row('数字测试') == caller_row and panel not in m.nodes
    assert not any(timer[1]==16 for timer in m.timers.values())

    # Leaving while the panel is still entering must start at its displayed
    # position. The returning page keeps its new widgets through the handoff.
    tap(visible_row('测试'))
    m.frame(112)
    entering_panel = keyboard_panel()
    interrupted_y = entering_panel['style'][8]
    assert 284 < interrupted_y < 480
    m.click(header_button(6))
    m.frame(0)
    assert keyboard_panel() is entering_panel
    assert entering_panel['style'][8] == interrupted_y
    for _ in range(24):
        m.frame()
        if any(n['text']=='测试' and visible(h) for h,n in m.nodes.items()):
            break
    caller_row = visible_row('测试')
    m.frame(4_000)
    assert visible_row('测试') == caller_row
    assert not any(n is entering_panel for n in m.nodes.values())

    # A second Back during input dismissal should reach module details after
    # the live panel finishes moving, without waiting for a third press.
    for control, height in [('测试', 196), ('数字测试', 218)]:
        tap(visible_row(control))
        m.frame(4_000)
        panel, = (h for h, n in m.nodes.items() if under(h, root) and n.get('size') == (336, height))
        back = header_button(6)
        tap(back)
        m.frame(64)
        offset = m.nodes[panel]['style'][8]
        m.click(back)
        assert m.nodes[panel]['style'][8] == offset
        m.frame(256)
        assert panel not in m.nodes
        m.frame()
        m.frame(4_000)
        tap(visible_row('进入插件页面'))
        m.frame(4_000)
        root = route_of(visible_row(control))

    def toggle_motion_from_keyboard():
        # Keyboard, module details and module list each own one return step.
        for _ in range(3):
            tap(header_button(6));m.frame(4_000)
        tap(visible_row('动效预览'));m.frame(4_000)
        tap(visible_row('减少动态效果'))
        tap(header_button(6));m.frame(4_000)
        tap(visible_row('模块管理'));m.frame(4_000)
        tap(visible_row('键盘'));m.frame(4_000)
        tap(visible_row('进入插件页面'));m.frame(4_000)
        return route_of(visible_row('测试'))

    # Exercise the production reduced-motion toggle before opening either
    # editor again. Return should commit in one repaint without a retire timer.
    root = toggle_motion_from_keyboard()
    for control, height in [('测试',196),('数字测试',218)]:
        tap(visible_row(control))
        panel, = (h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(336,height))
        assert m.nodes[panel]['style'][8] == 480-height
        tap(header_button(6))
        assert panel not in m.nodes and visible_row(control)
        assert not any(timer[1]==16 for timer in m.timers.values())

    root = toggle_motion_from_keyboard()
    m.select('测试');m.tick(150)
    m.files[key(item['disable_request'])]=b'1'
    assert m.advance()==1_000_000;m.tick(150);assert m.advance()==1_000_000
    m.frame(4_000)
    assert m.files[key(item['load_result'])]==b'disabled\n'
    assert '请输入' not in labels(root) and '123' not in labels(root)
    print(report['target_id']+': keyboard handoff, fast Back, pause/resume, interrupted entry, reduced motion, input, paging, retained scroll and stop passed')


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('ap',type=Path);p.add_argument('build',type=Path)
    a=p.parse_args();verify(a.ap.read_bytes(),a.build)
