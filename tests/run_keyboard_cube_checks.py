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
    assert item['default_enabled'] and item['bundled_asset']=='cube-keyboard.bin'
    bundled=(build/'assets'/item['bundled_asset']).read_bytes()
    assert bundled==(build/item['artifact']).read_bytes()
    assert hashlib.sha256(bundled).hexdigest()==item['package_sha256']
    n67=report['device_id']=='n67'
    if n67:
        m=N67MotionProbe(ap,item['module_path'])
        assert m.stage({'n67-stage1.bin':(build/'assets/n67-stage1.bin').read_bytes()},
                       (build/'assets/chaos_core.n67b').read_bytes())[0]==0
        m.phase='ui';m.owner(True);m.cpu.mem_write(0x20003000,b'R')
        assert m.call(m.words(m.driver+12)[0],0,0x20003000,1)==1
        assert m.advance()==1_000_000
    else:
        class KeyboardProbe(MultiCubeProbe):
            def node(self, kind, parent=0):
                handle = super().node(kind, parent)
                # Exercise actual flag clearing rather than assuming zero defaults.
                if kind == 'lv_obj_create':
                    self.nodes[handle]['flags'] |= 0x8000 | 0x100
                return handle
        m=KeyboardProbe(ap,packages);m.boot((build/'chaos_core.ko').read_bytes())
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
        # The outer child is the viewport; its canvas owns the route.
        while m.nodes[m.nodes[row]['parent']]['parent'] != app:
            row = m.nodes[row]['parent']
        viewport = m.nodes[m.nodes[row]['parent']]
        assert viewport['size'] == m.nodes[row]['size'] == (336, 480)
        return row

    tap(header_button(258));m.frame(4_000)
    tap(visible_row('模块管理'));m.frame(4_000)
    tap(visible_row('键盘'));m.frame(4_000)
    manager = route_of(visible_row('进入模块页面'))
    assert '模块管理' in labels(manager) and '进入模块页面' in labels(manager),labels(manager)
    assert '启用 版本号: '+item['version'] in labels(manager)
    for title,color,y in [('进入模块页面',0xFF2478F5,240),('删除模块',0xFFF52427,354)]:
        legend,=[n for h,n in m.nodes.items() if under(h,manager) and n['text']==title]
        card=m.nodes[legend['parent']]
        assert card['size']==(324,106) and card['style'][32]==color
        assert (card['style'][7],card['style'][8],card['style'][11])==(6,y+80,36)
        assert card['events']
    entry = visible_row('进入模块页面')
    tap(entry)
    tools = route_of(visible_row('混合输入测试'))
    assert m.nodes[tools]['style'][7] == 336
    m.frame(64)
    assert 0 < m.nodes[tools]['style'][7] < 336
    m.frame(4_000)
    assert m.nodes[tools]['style'][7] == 0
    tap(header_button(6))
    m.frame(64)
    assert 0 < m.nodes[tools]['style'][7] < 336
    m.frame(4_000)
    assert tools not in m.nodes and visible_row('进入模块页面') == entry
    tap(entry);m.frame(4_000)
    root = route_of(visible_row('混合输入测试'))
    assert '混合输入测试' in labels(root) and '请输入' not in labels(root)
    test_row, = (n['parent'] for h, n in m.nodes.items() if under(h, root) and n['text'] == '混合输入测试')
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
        return next(n for h,n in m.nodes.items() if under(h,root) and n.get('size')==(336,249))
    editor, = (h for h,n in m.nodes.items() if under(h,root)
               and n['parent']==keyboard_panel()['parent'] and n.get('size')==(336,151)
               and n.get('scroll_dir') is None and n['style'].get(33)==144)
    assert m.nodes[editor]['style'][8] == 80
    start_y=keyboard_panel()['style'][8]
    assert start_y == 480
    def check_thumb(reduced=False):
        keys=viewport((330,170))
        track, = (h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(80,6))
        thumb, = (n for n in m.nodes.values() if n['parent']==track)
        for x,pos,width in [(0,0,41),(-20,0,31),(0,0,41),(311,39,41),(333,50,30),(311,39,41)]:
            m.nodes[keys]['scroll_x']=x
            m.event(keys,11 if n67 else 12)
            if reduced:
                pos,width=(0 if x<=0 else 39),41
            assert (thumb['style'][7],thumb['size'])==(pos,(width,6)),(x,thumb)
        m.nodes[keys]['scroll_x']=0
    check_thumb()
    m.nodes[viewport((330,170))]['scroll_x']=176
    # Real callback bursts without ticking the repaint timer used to lose IHAO.
    def key_target(letter):
        nodes=[n['parent'] for h,n in m.nodes.items() if under(h,root) and n['text']==letter and m.nodes[n['parent']]['events']]
        assert len(nodes)==1
        return nodes[0]
    def raw_key(letter):
        m.click(key_target(letter))
    letter = key_target('N')
    fill, = (h for h, n in m.nodes.items() if n['parent'] == letter and n.get('size') == (56,56))
    base_color = m.nodes[fill]['style'][32]
    m.event(letter, 1)
    assert m.nodes[fill]['style'][32] != base_color
    assert m.nodes[letter]['size'] == (60,60)
    m.event(letter, 3)
    m.frame(200)
    assert 231 < keyboard_panel()['style'][8] < start_y
    assert m.nodes[editor]['style'][33] < 144
    assert m.nodes[fill]['style'][32] == base_color
    assert '拼音: n' not in labels(root)
    raw_key('N')
    assert '拼音: n' not in labels(root)
    m.frame()
    assert '拼音: n' in labels(root)
    m.frame(4_000)
    assert keyboard_panel()['style'][8] == 231 and editor not in m.nodes
    for letter in 'I':raw_key(letter)
    m.frame();assert_scroll((330,170),176)
    m.nodes[viewport((152,56))]['scroll_x']=80
    for letter in 'HAO':raw_key(letter)
    # The still-visible ni candidate must not select index zero from new nihao.
    stale,=[n['parent'] for h,n in m.nodes.items() if under(h,root) and n['text']=='你' and m.nodes[n['parent']]['events']]
    m.click(stale)
    m.frame();assert_scroll((330,170),176);assert_scroll((152,56),80)
    assert '拼音: nihao' in labels(root) and '你好' in labels(root)
    preedit,=[n for h,n in m.nodes.items() if under(h,root) and n['text']=='拼音: nihao']
    panel=m.nodes[preedit['parent']]
    assert panel['style'][8]+panel['size'][1]<=231 # native viewport visibility.
    assert '输入方式' not in labels(root)
    def expand_candidates():
        arrow, = (h for h,n in m.nodes.items() if visible(h) and n.get('size')==(37,60) and n['events'])
        tap(arrow)
        assert '收起' in labels(root) and 'Q' not in labels(root)
        assert keyboard_panel()['style'][8]==231
    expand_candidates()
    tap(header_button(6));assert_scroll((330,170),176)
    assert '拼音: nihao' in labels(root)
    expand_candidates()
    m.select('你好');assert '你好' in labels(root);assert_scroll((330,170),176)
    for letter in 'SHI':m.select(letter)
    assert '下一组候选' not in labels(root)
    expand_candidates()
    first_batch = labels(root)
    m.select('下一组');assert '收起' in labels(root) and labels(root)!=first_batch
    m.select('上一组');assert first_batch==labels(root)
    m.select('收起');assert_scroll((330,170),176)
    assert_scroll((152,56),0)
    # Backspace clears composition first and then one complete Chinese scalar.
    for _ in range(4):
        targets=[h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(60,60)
                 and n['style'].get(7)==270 and n['style'].get(8)==0 and n['events']]
        assert len(targets)==1;m.click(targets[0]);m.tick(150);assert_scroll((330,170),176)
    assert '你' in labels(root) and '你好' not in labels(root)
    # Cancel this test and start a clean generation; no spelling/candidate leaks.
    back=header_button(6)
    m.click(back);m.frame();m.frame(4_000);m.select('混合输入测试');m.frame()
    assert 'nihao' not in labels(root) and 'shi' not in labels(root)
    m.select('中') # Chinese -> English.
    m.nodes[viewport((330,170))]['scroll_x']=176
    language,=[n for h,n in m.nodes.items() if under(h,root) and n['text']=='EN']
    button=m.nodes[language['parent']]
    assert button['size']==(60,60) and button['style'][7]==6 and button['style'][8]==0
    m.select('EN');m.select('中') # direct Chinese/English, no symbol cycle.
    assert_scroll((330,170),176)
    if n67:
        assert 0x3c600000+32*64 in {n['style'].get(87) for h,n in m.nodes.items() if under(h,root)}
    def keycap(x,y,viewport=False):
        candidates=[h for h,n in m.nodes.items() if under(h,root) and n['events'] and n.get('size')==(60,60)
                    and n['style'].get(7)==x and n['style'].get(8)==y]
        if viewport:
            candidates=[h for h in candidates if m.nodes[m.nodes[h]['parent']].get('size') in [(641,170),(833,170)]]
        assert len(candidates)==1,(x,y,candidates)
        m.click(candidates[0]);m.tick(150)
    def check_letters(upper):
        keys = viewport((330,170))
        rows = ['QWERTYUIOP','ASDFGHJKL','ZXCVBNM']
        for row, letters in enumerate(rows):
            for col, ch in enumerate(letters if upper else letters.lower()):
                handle = key_target(ch)
                assert under(handle, keys)
                style = m.nodes[handle]['style']
                assert (style[7],style[8]) == (row*32 + col*64,row*55)
    check_letters(False)
    indev = m.motion_event_address + 0x100 if n67 else 0
    m.frame(4_000)
    assert not keyboard_panel()['flags'] & (0x8000 | 0x100)
    # Model an LVGL horizontal scroll followed by a spurious CLICKED.
    # Let Core handle the actual press/move/release and queued navigation.
    for start,dx,ch in [(0,85,'w'),(176,85,'t'),(176,-85,'u'),(311,-85,'o')]:
        target = key_target(ch)
        keys = viewport((330,170))
        m.nodes[keys]['scroll_x'] = start
        before = labels(root)
        x = 6 + m.nodes[target]['style'][7] + 30 - start
        m.pointer = (x,327)
        m.event(target,1,indev)
        m.pointer = (x+dx,329)
        m.event(target,2,indev)
        end = max(0,min(311,start-dx))
        m.nodes[keys]['scroll_x'] = end
        m.event(keys,11 if n67 else 12)
        m.event(target,8,indev)
        if n67: m.event(target,7,indev)
        else: m.click(target)
        m.frame();m.tick(150);m.frame(4_000)
        assert visible(target) and labels(root)==before, (start,dx,ch,labels(root))
        assert_scroll((330,170),end)
    m.pointer = (-1,-1)
    m.nodes[viewport((330,170))]['scroll_x']=176
    print(report['target_id']+': left/right key drags in middle and both end stops passed')
    for letter in 'qw':raw_key(letter)
    m.tick(150);assert_scroll((330,170),176)
    assert 'qw' in labels(root)
    # Caps, space, Unicode symbols and whole-codepoint backspace.
    shift,=[h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(92,60) and n['style'].get(7)==72]
    m.click(shift);m.tick(150);assert_scroll((330,170),176);check_letters(True);m.select('E');assert_scroll((330,170),176)
    assert 'qwE' in labels(root)
    print('26 lowercase + 26 uppercase legends and Shift input qwE passed')
    keycap(512,110,True)
    assert 'qwE ' in labels(root)
    m.select('123');m.nodes[viewport((330,170))]['scroll_x']=240
    m.select('“');m.select('。');assert_scroll((330,170),240)
    assert 'qwE “。' in labels(root)
    backspace,=[h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(60,60) and n['style'].get(7)==270]
    m.click(backspace);m.tick(150);assert_scroll((330,170),240)
    assert 'qwE “' in labels(root)
    english,=[h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(192,60) and n['style'].get(7)==72]
    m.click(english);m.tick(150);assert_scroll((330,170),176)
    m.frame(4_000)
    # The visible header must still commit edits queued before the next repaint.
    confirm = header_button(258)
    raw_key('X');raw_key('Y')
    m.click(confirm);m.tick(150)
    caller, = (h for h,n in m.nodes.items() if under(h,root) and n['text']=='混合输入测试')
    assert not visible(caller)
    m.frame(64)
    first = keyboard_panel()['style'][8]
    assert 231 + 249 // 8 < first < 480,first
    m.frame(128)
    last = keyboard_panel()['style'][8]
    assert max(first,231 + 249 * 2 // 3) < last < 480,last
    assert visible(caller)
    m.frame(4_000)
    assert {'混合输入测试','qwE “XY'} <= labels(root),labels(root)
    m.select('混合输入测试');m.tick(150)
    m.select('中');m.select('r')
    # Header back cancels edits and restores prior accepted test value.
    back=header_button(6)
    m.click(back);m.tick(150);m.frame(4_000)
    assert {'混合输入测试','qwE “XY'} <= labels(root) and 'qwE “XYr' not in labels(root)
    # Outside the key panel, the Tools canvas must still accept right-swipe.
    tap(visible_row('混合输入测试'));m.frame(4_000)
    assert keyboard_panel()['style'][8] == 231
    m.pointer = (195,152)
    consumed = m.consumed_swipes
    m.swipe_direction = 2
    if n67: m.cpu.mem_write(indev + 0x40, bytes([2 << 4]))
    m.event(root,12 if n67 else 13,indev)
    m.swipe_direction = 0
    m.pointer = (-1,-1)
    m.frame();m.frame(4_000)
    assert m.consumed_swipes == consumed + 1
    assert visible_row('混合输入测试') and 'qwE “XY' in labels(root)
    assert not any(visible(h) and n.get('size')==(336,249) for h,n in m.nodes.items())
    print(report['target_id']+': right-swipe above keyboard returns once and preserves committed text')
    tap(visible_row('数字测试'))
    numeric, = (h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(336,271))
    numeric_editor, = (h for h,n in m.nodes.items() if n['parent']==m.nodes[numeric]['parent']
                       and n.get('size')==(336,129) and n['style'].get(33)==144)
    assert m.nodes[numeric]['style'][8] == 480
    m.frame(112)
    assert 209 < m.nodes[numeric]['style'][8] < 480
    assert m.nodes[numeric_editor]['style'][33] < 144
    m.frame(4_000)
    assert m.nodes[numeric]['style'][8] == 209 and numeric_editor not in m.nodes
    tap(header_button(6))
    m.frame(160)
    assert 209 < m.nodes[numeric]['style'][8] < 480 and visible_row('数字测试')
    m.frame(4_000)
    assert '数字测试' in labels(root) and numeric not in m.nodes

    # The demo opts into a percent suffix. The accepted bytes stay numeric.
    tap(visible_row('数字测试'));m.frame(4_000)
    assert {'数字输入','调整至','12%'} <= labels(root),labels(root)
    confirm = header_button(258)
    raw_key('8')
    tap(confirm);m.frame(4_000)
    assert '128' in labels(root) and '128%' not in labels(root),labels(root)
    # Collapsing a conversation keeps the draft and does not accept it.
    tap(visible_row('对话测试'));m.frame(4_000)
    assert {'对话','输入消息'} <= labels(root),labels(root)
    tap(header_button(258));m.frame(4_000)
    assert {'切换语言','取消输入'} <= labels(root),labels(root)
    tap(visible_row('切换语言'));m.frame(4_000)
    assert '123' in labels(root) and '取消输入' not in labels(root)
    raw_key('a');m.frame(4_000)
    assert 'a' in labels(root)
    def composer():
        return next(n for h,n in m.nodes.items() if visible(h) and n.get('size')==(336,60))
    def reopen():
        hit, = (h for h,n in m.nodes.items() if visible(h) and n['events']
                and n.get('size')==(258,60) and n['style'][8]==0)
        m.click(hit);m.frame(0)
    tap(header_button(6));m.frame(96)
    y = composer()['style'][8]
    assert 166 < y < 406 and 65 <= keyboard_panel()['style'][8] - y <= 74
    reopen()
    assert composer()['style'][8] == y
    m.frame(4_000)
    assert composer()['style'][8] == 166
    tap(header_button(6));m.frame(4_000)
    assert composer()['style'][8] == 406 and 'a' in labels(root)
    assert not any(visible(h) and n['text'] in ('q','Q') for h,n in m.nodes.items())
    reopen();m.frame(4_000)
    assert 'q' in labels(root) and 'a' in labels(root)
    send, = (h for h,n in m.nodes.items() if visible(h) and n['events']
             and n.get('size')==(60,60) and n['style'][7]==270 and n['style'][8]==0 and m.nodes[n['parent']]['size']==(336,60))
    raw_key('b')
    tap(send);m.frame(4_000)
    assert {'对话测试','ab','128','qwE “XY'} <= labels(root),labels(root)
    tap(visible_row('对话测试'));m.frame(4_000)
    tap(header_button(258));m.frame(4_000)
    tap(visible_row('取消输入'));m.frame(4_000)
    assert '对话测试' in labels(root) and 'ab' in labels(root)

    # Pause during dismissal after a second Back. Neither the retired editor
    # nor the pending return may run after the page resumes.
    tap(visible_row('数字测试'));m.frame(4_000)
    panel, = (h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(336,271))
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
    assert not any(timer[1] in (1, 8, 15, 16) for timer in m.timers.values())

    # Leaving while the panel is still entering must start at its displayed
    # position. The returning page keeps its new widgets through the handoff.
    tap(visible_row('混合输入测试'))
    m.frame(112)
    entering_panel = keyboard_panel()
    interrupted_y = entering_panel['style'][8]
    assert 231 < interrupted_y < 480
    m.click(header_button(6))
    m.frame(0)
    assert keyboard_panel() is entering_panel
    assert entering_panel['style'][8] == interrupted_y
    for _ in range(24):
        m.frame()
        if any(n['text']=='混合输入测试' and visible(h) for h,n in m.nodes.items()):
            break
    caller_row = visible_row('混合输入测试')
    m.frame(4_000)
    assert visible_row('混合输入测试') == caller_row
    assert not any(n is entering_panel for n in m.nodes.values())

    # A second Back during input dismissal should reach module details after
    # the live panel finishes moving, without waiting for a third press.
    for control, height in [('混合输入测试', 249), ('数字测试', 271)]:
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
        tap(visible_row('进入模块页面'))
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
        tap(visible_row('进入模块页面'));m.frame(4_000)
        return route_of(visible_row('混合输入测试'))

    # Exercise the production reduced-motion toggle before opening either
    # editor again. Return should commit in one repaint without a retire timer.
    root = toggle_motion_from_keyboard()
    for control, height in [('混合输入测试',249),('数字测试',271),('对话测试',249)]:
        tap(visible_row(control))
        panel, = (h for h,n in m.nodes.items() if under(h,root) and n.get('size')==(336,height))
        assert m.nodes[panel]['style'][8] == 480-height
        if height==249:check_thumb(True)
        tap(header_button(6))
        assert panel not in m.nodes
        if control == '对话测试':
            # The first down arrow collapses the keys without cancelling.
            assert '对话' in labels(root) and composer()['style'][8] == 406
            tap(header_button(6))
        assert visible_row(control)
        assert not any(timer[1] in (1, 8, 15, 16) for timer in m.timers.values())

    root = toggle_motion_from_keyboard()
    m.select('混合输入测试');m.tick(150)
    m.files[key(item['disable_request'])]=b'1'
    assert m.advance()==1_000_000;m.tick(150);assert m.advance()==1_000_000
    m.frame(4_000)
    assert m.files[key(item['load_result'])]==b'disabled\n'
    assert '请输入' not in labels(root) and '123' not in labels(root)
    print(report['target_id']+': dialog collapse, draft, More and send, mixed and numeric handoff, fast Back, pause/resume, interrupted entry, reduced motion, input, paging, retained scroll and stop passed')


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('ap',type=Path);p.add_argument('build',type=Path)
    a=p.parse_args();verify(a.ap.read_bytes(),a.build)
