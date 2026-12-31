#!/usr/bin/env python3
"""Execute production Core press motion with each target's loader and modeled GUI.

The native callback, clock delta, spring and object ownership execute as ARM.
The GUI, clock and OS services remain models. Visual/real-device acceptance is separate.
"""
import argparse
import hashlib
import json
from pathlib import Path
import struct
from unicorn import UC_HOOK_CODE

from run_p67_cube_intake_checks import CubeUiProbe
from run_p67_stock_module_checks import SCRATCH
from run_n67_cube_checks import IntakeMachine


class MotionProbe(CubeUiProbe):
    def __init__(self, ap, package):
        self.milliseconds = 91_680_000
        self.pointer = (-1, -1)
        self.swipe_direction = 0
        self.slide_writes = {}
        self.consumed_swipes = 0
        super().__init__(ap, package)
        address = 0x0C3DADB0
        self.services[address] = self.device_property
        self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=address, end=address)

    def device_property(self, name, output, default):
        value = {'ro.product.model': 'Xiaomi Smart Band 10 Pro',
                 'ro.build.version': '3.101.043'}.get(self.string(name), '')
        self.cpu.mem_write(output, value.encode() + b'\0')
        return len(value)

    def gui(self, name, a, b, c, d):
        if name in ('lvx_object_align', 'lvx_object_set_size', 'lv_obj_set_style_bg_opa', 'home_style_set'):
            self.slide_writes[a] = self.slide_writes.get(a, 0) + 1
        if name == 'lv_obj_get_scroll_bottom':
            return self.nodes[a].get('scroll_bottom', 0)
        if name == 'lv_indev_active':
            return SCRATCH + 0x900
        if name == 'lv_indev_get_gesture_dir':
            assert a == SCRATCH + 0x900
            return self.swipe_direction
        if name == 'lv_indev_get_point':
            self.cpu.mem_write(b, struct.pack('<ii', *self.pointer))
            return 0
        if name == 'lv_indev_wait_release':
            self.consumed_swipes += 1
            return 0
        return super().gui(name, a, b, c, d)

    def clock_gettime(self, clock_id, out):
        # The .043 startup worker and UI both time the screen lease with
        # CLOCK_MONOTONIC. Realtime rendering remains UI-only.
        assert (self.target == "p67-3.101.043" and clock_id == 1) or (self.ui_phase and clock_id == 0)
        seconds, milliseconds = divmod(self.milliseconds, 1_000)
        self.cpu.mem_write(out, struct.pack('<qi', seconds, milliseconds * 1_000_000))
        return 0

    def create_timer(self, callback, period, context):
        if period != 16 or not self.ui_phase:
            return super().create_timer(callback, period, context)
        assert self.ui_phase and callback & 1 and context == 0
        handle = self.alloc(4)
        self.timers[handle] = (callback, period)
        return handle

    def event(self, target, code, parameter=0):
        self.ui_phase = True
        event = getattr(self, 'motion_event_address', SCRATCH + 0x800)
        self.cpu.mem_write(event, struct.pack('<IIIII', target, target, code, 0, parameter) + bytes(8))
        callbacks = [callback for callback, filter_code, _ in self.nodes[target]['events']
                     if filter_code == code]
        assert callbacks, (target, code)
        for callback in callbacks:
            self.call(callback, event)

    def frame(self, elapsed=16):
        self.milliseconds += elapsed
        if any(entry[1] in (1, 8, 15, 16) for entry in self.timers.values()):
            self.tick(16)


class N67MotionProbe(IntakeMachine):
    def __init__(self, ap, module_path):
        self.milliseconds = 91_680_000
        self.pointer = (-1, -1)
        self.consumed_swipes = 0
        self.motion_event_address = 0x20002000
        super().__init__(ap, module_path)

    def hook(self, cpu, address, size, data):
        if self.functions.get(address) == 'lv_obj_get_scroll_bottom':
            return self.ret(self.nodes[self.args()[0]].get('scroll_bottom', 0))
        if self.functions.get(address) == 'lv_indev_get_point':
            _, output, _, _ = self.args()
            cpu.mem_write(output, struct.pack('<hh', *self.pointer))
            return self.ret(0)
        if self.functions.get(address) == 'lv_indev_wait_release':
            self.consumed_swipes += 1
            return self.ret(0)
        if self.functions.get(address) == 'nuttx_clock_gettime':
            clock_id, out, _, _ = self.args()
            assert self.phase == 'ui' and clock_id == 0
            seconds, milliseconds = divmod(self.milliseconds, 1_000)
            cpu.mem_write(out, struct.pack('<qi', seconds, milliseconds * 1_000_000))
            return self.ret(0)
        if self.functions.get(address) == 'lv_obj_delete':
            root = self.args()[0]
            removed = {root}
            while True:
                children = {handle for handle, node in self.nodes.items() if node['parent'] in removed}
                if children <= removed:
                    break
                removed |= children
            for handle in removed:
                self.nodes.pop(handle, None)
        return super().hook(cpu, address, size, data)

    event = MotionProbe.event
    frame = MotionProbe.frame


def check_navigation(probe, n67):
    root = probe.mount(0)
    baseline = list(probe.navigation)
    gesture_code = 12 if n67 else 13
    indev = probe.motion_event_address + 0x100 if n67 else SCRATCH + 0x900

    def shown(handle):
        while handle != root:
            node = probe.nodes[handle]
            if node['flags'] & 1:
                return False
            handle = node['parent']
            if handle not in probe.nodes:
                return False
        return True

    def rows(text):
        return [node['parent'] for handle, node in probe.nodes.items()
                if node['text'] == text and shown(handle)]

    def header(x):
        button, = [handle for handle, node in probe.nodes.items()
                   if node.get('size') == (72, 72) and node['style'].get(7) == x
                   and shown(handle) and any(code == 7 for _, code, _ in node['events'])]
        return button

    def swipe(direction, target=None):
        if target is None:
            target = [handle for handle, node in probe.nodes.items() if shown(handle)
                      and node.get('size') == (336, 480)
                      and any(code == gesture_code for _, code, _ in node['events'])][-1]
        assert not probe.nodes[target]['flags'] & 0x8000
        probe.swipe_direction = direction
        if n67:
            probe.cpu.mem_write(indev + 0x40, bytes([direction << 4]))
        probe.event(target, gesture_code, indev)

    def pages():
        return [h for h, n in probe.nodes.items() if n.get('size') == (336, 480)
                and n['events'] and probe.nodes.get(n['parent'], {}).get('parent') == root]

    def offset(handle):
        return struct.unpack('<i', struct.pack('<I', probe.nodes[handle]['style'][7]))[0]

    def rear_position(rear, front):
        viewport = probe.nodes[rear]['parent']
        assert probe.nodes[rear]['size'] == probe.nodes[viewport]['size'] == (336, 480)
        assert offset(viewport) + 336 == offset(front)
        x = offset(viewport) + offset(rear)
        assert abs(3 * x + 336 - offset(front)) <= 2
        return x

    home_more = header(258)
    home_back = header(6)
    probe.event(header(258), 7)
    assert not rows('关于')
    if n67:
        probe.frame()
    else:
        assert sum(rate == 1 for _, rate in probe.timers.values()) == 1
        probe.milliseconds += 1
        probe.tick(1)
        assert not any(rate == 1 for _, rate in probe.timers.values())
        assert sum(rate == 8 for _, rate in probe.timers.values()) == 1
    home, settings = pages()

    def shade_of(page):
        scrim, = [handle for handle, node in probe.nodes.items()
                  if node['parent'] == page and node.get('size') == (336, 480)
                  and all(code == 25 for _,code,_ in node['events']) and not node['flags'] & (1 | 2)
                  and not any(child['parent'] == handle for child in probe.nodes.values())]
        return scrim

    # Keep the actual controls attached to their moving page, including
    # the first frame. No fixed overlay or replacement artwork.
    assert probe.nodes[home_more]['parent'] == probe.nodes[home_back]['parent'] == home
    settings_back, = [h for h,n in probe.nodes.items() if n['parent'] == settings
                      and n.get('size') == (72, 72) and n['events']]
    assert shown(home_more) and shown(home_back) and shown(settings_back)
    scrim = shade_of(home)
    assert shown(home) and shown(settings) and probe.nodes[settings]['style'][7] == 336
    if n67:
        probe.frame(64)
    else:
        previous = 336
        for elapsed in (15, 16, 15, 18):
            probe.milliseconds += elapsed
            probe.tick(8)
            assert 0 < offset(settings) < previous
            previous = offset(settings)
            rear_position(home, settings)
    before = probe.nodes[settings]['style'][7]
    home_x = rear_position(home, settings)
    assert -112 < home_x < 0 < before < 336
    assert shown(home_more) and shown(home_back) and shown(settings_back)
    assert 0 < probe.nodes[scrim]['style'][33] < 148
    if not n67:
        # Two callbacks at the same timestamp must not invalidate either page.
        layers = (home, probe.nodes[home]['parent'], settings, scrim)
        writes = [probe.slide_writes[h] for h in layers]
        probe.frame(0)
        assert [probe.slide_writes[h] for h in layers] == writes
    probe.frame(64)
    assert 0 < probe.nodes[settings]['style'][7] < before and shown(home)
    probe.frame(4_000)
    assert scrim not in probe.nodes and not shown(home)
    assert probe.nodes[settings]['style'][7] == 0
    about, = rows('关于')
    assert probe.navigation == baseline
    swipe(4)
    assert probe.consumed_swipes == 0
    container = probe.nodes[about]['parent']
    check_scroll_indicator(probe, container, n67)
    probe.nodes[container]['scroll_y'] = 24
    probe.event(about, 7)
    probe.frame()
    scrim = shade_of(settings)
    detail, = [h for h in pages() if h not in (home, settings)]
    probe.frame(128)
    assert rows('Chaos Core') and shown(about)
    in_progress = probe.nodes[detail]['style'][7]
    swipe(2, detail)
    assert probe.nodes[detail]['style'][7] == in_progress
    probe.frame(48)
    during_return = probe.nodes[detail]['style'][7]
    assert in_progress < during_return < 336
    # Reopen the same route during its return. Both live layers stay in place
    # until the next frame, and the reopened route moves in the new direction.
    probe.event(about, 7)
    assert probe.nodes[detail]['style'][7] == during_return
    probe.frame(48)
    assert 0 < probe.nodes[detail]['style'][7] < during_return
    swipe(2, detail)
    probe.frame(224)
    assert shown(about) and probe.consumed_swipes == 2
    assert detail not in probe.nodes and scrim not in probe.nodes
    assert probe.nodes[container]['scroll_y'] == 24
    management, = rows('模块管理')
    probe.event(management, 7)
    probe.frame()
    probe.frame(4_000)
    assert not shown(management) and rows('模块管理')
    swipe(2)
    probe.frame()
    probe.frame(4_000)
    assert shown(management) and probe.consumed_swipes == 3
    # Back and another swipe in the same frame must not close the launcher.
    probe.event(header(6), 7)
    swipe(2)
    probe.frame()
    probe.frame(4_000)
    assert probe.navigation == baseline
    assert not rows('关于')
    assert header(258) == home_more and header(6) == home_back and settings_back not in probe.nodes
    assert probe.nodes[home]['flags'] & 0x8000 and not probe.nodes[home]['flags'] & 2
    probe.event(header(258), 7)
    probe.frame()
    probe.frame(48)
    assert shown(home)
    swipe(2, home)
    probe.frame(4_000)
    assert not rows('关于') and probe.navigation == baseline
    assert probe.nodes[home]['flags'] & 0x8000 and not probe.nodes[home]['flags'] & 2
    probe.event(header(258), 7)
    probe.frame()
    probe.frame(4_000)
    module, = rows('模块管理')
    probe.pointer = (30, 253)
    probe.event(module, 1, indev)
    probe.pointer = (270, 254)
    probe.event(module, 7, indev)
    probe.frame()
    probe.frame()
    probe.frame(4_000)
    assert probe.navigation == baseline and not rows('模块管理')
    probe.pointer = (-1, -1)
    # A different destination requested before the Settings push has settled
    # must survive as a second animated transition.
    probe.event(header(258), 7)
    probe.frame()
    fast_about, = rows('关于')
    probe.event(fast_about, 7)
    probe.frame(64)
    assert not rows('Chaos Core')
    probe.frame(4_000)
    probe.frame()
    assert rows('Chaos Core')
    probe.frame(4_000)
    # Two actual return requests can queue before the first redraw. The
    # second accelerates the active pair, without skipping its visual state.
    probe.event(header(6), 7)
    swipe(2)
    probe.frame()
    probe.frame(64)
    assert rows('Chaos Core') and rows('关于')
    probe.frame(192)
    assert not rows('Chaos Core') and rows('关于')
    probe.frame()
    probe.frame(4_000)
    assert not rows('关于') and probe.navigation == baseline
    # A swipe starting on a row previews Back while held, and can reverse
    # direction without handing off to a timed animation until release.
    probe.event(header(258), 7)
    probe.frame()
    probe.frame(4_000)
    row, = rows('关于')
    surface, = [h for h in pages() if h != home]

    def backdrop_x():
        if surface in probe.nodes:
            return rear_position(home, surface)
        assert offset(probe.nodes[home]['parent']) == 0
        return offset(home)

    probe.pointer = (125, 360)
    probe.event(row, 1, indev)
    probe.frame(48)
    probe.pointer = (205, 361)
    probe.event(row, 2, indev)
    assert shown(home) and abs(probe.nodes[surface]['style'][7] - 68) <= 1
    first_backdrop_x = backdrop_x()
    assert -112 < first_backdrop_x < 0
    probe.frame(160)
    assert abs(probe.nodes[surface]['style'][7] - 68) <= 1
    assert backdrop_x() == first_backdrop_x
    probe.pointer = (149, 360)
    probe.event(row, 2, indev)
    assert abs(probe.nodes[surface]['style'][7] - 12) <= 1
    assert -112 <= backdrop_x() < first_backdrop_x
    probe.event(row, 8, indev)
    probe.frame(4_000)
    assert shown(row) and not shown(home)
    probe.pointer = (125, 360)
    probe.event(row, 1, indev)
    probe.frame(48)
    probe.pointer = (278, 360)
    probe.event(row, 2, indev)
    assert shown(home) and abs(probe.nodes[surface]['style'][7] - 141) <= 1
    last_x = backdrop_x()
    assert first_backdrop_x < last_x < 0
    probe.event(row, 8, indev)
    for _ in range(28):
        probe.frame(16)
        x = backdrop_x()
        assert last_x <= x <= 0
        if surface in probe.nodes:
            assert x + 336 >= probe.nodes[surface]['style'][7]
        last_x = x
    probe.frame(4_000)
    assert surface not in probe.nodes and shown(home) and probe.navigation == baseline
    assert backdrop_x() == 0
    # Stationary hit geometry lets a swipe interrupt the moving pages even if
    # the device sends pointer movement without a native Gesture event.
    probe.event(header(258), 7)
    probe.frame()
    probe.frame(48)
    edge, = [handle for handle, node in probe.nodes.items()
             if node['parent'] == root and node.get('size') == (44, 400)]
    assert probe.nodes[edge]['flags'] & 0x2000  # retain the press beyond x=44
    probe.pointer = (26, 280)
    probe.event(edge, 1, indev)
    probe.pointer = (168, 282)
    probe.event(edge, 2, indev)
    probe.event(edge, 8, indev)
    probe.frame(4_000)
    assert edge not in probe.nodes and not rows('关于')
    # A right swipe before the push has created its pages cancels the pending
    # request and returns gesture ownership to the launcher's home surface.
    probe.event(header(258), 7)
    swipe(2, home)
    probe.frame()
    assert not rows('关于') and probe.nodes[home]['flags'] & 0x8000
    probe.pointer = (-1, -1)
    probe.event(header(6), 7)
    assert probe.navigation == baseline + ['back']


def check_scroll_indicator(probe, container, n67):
    scroll = 11 if n67 else 12
    viewport = probe.nodes[container]

    def move(position, remaining):
        viewport.update(scroll_y=position, scroll_bottom=remaining)
        probe.event(container, scroll)

    def overlays():
        return [node for node in probe.nodes.values()
                if node['parent'] == container and node['flags'] & 0x40000]

    move(0, -20)
    assert not overlays(), 'An unscrollable page reserves no indicator objects'
    move(80, 320)
    track_handle, = [handle for handle, node in probe.nodes.items()
                     if node['parent'] == container and node['flags'] & 0x40000]
    track = probe.nodes[track_handle]
    thumb, = [node for node in probe.nodes.values() if node['parent'] == track_handle]
    assert track['size'] == (14, 86) and track['style'][7] == 315 and track['style'][8] == 157
    assert track['flags'] & (1 | 2 | 16) == 0
    assert thumb['style'][8] == 9 and thumb['size'] == (10, 44)
    probe.frame(520)
    assert 0 < thumb['style'][33] < 255
    move(424, -24)
    assert thumb['style'][33] == 255
    assert thumb['style'][8] == 52 and thumb['size'] == (10, 32)
    probe.frame(640)
    assert track['flags'] & 1


def check_gallery(probe, n67):
    def row(label):
        return next(node['parent'] for node in probe.nodes.values() if node['text'] == label)

    def child(parent, size):
        return next(key for key, node in probe.nodes.items()
                    if node['parent'] == parent and node.get('size') == size)

    root = probe.mount(8)
    toggle = row('开关')
    track = child(toggle, (76, 46))
    knob = child(track, (36, 36))
    initial = probe.nodes[track]['style'][32]
    probe.event(toggle, 7)
    assert probe.nodes[knob]['style'][7] == 5
    probe.frame(64)
    middle = probe.nodes[knob]['style'][7]
    assert 5 < middle < 35 and probe.nodes[track]['style'][32] != initial
    probe.event(toggle, 7)
    assert probe.nodes[knob]['style'][7] == middle
    for _ in range(80):
        probe.frame()
    assert probe.nodes[knob]['style'][7] == 5
    assert probe.nodes[track]['style'][32] == initial

    options = (row('选项一'), row('选项二'))
    rings = tuple(child(option, (36, 36)) for option in options)
    dots = tuple(child(ring, (24, 24)) for ring in rings)

    def check_choice(selected):
        assert tuple(not probe.nodes[ring]['flags'] & 1 for ring in rings) == (
            selected == 0, selected == 1)
        assert all(probe.nodes[option]['size'] == (324, 106) for option in options)
        ring, dot = probe.nodes[rings[selected]], probe.nodes[dots[selected]]
        opacity = ring['style'][33]
        assert dot['style'][33] == opacity
        diameter = ring['size'][0]
        x = struct.unpack('<i', struct.pack('<I', ring['style'][7]))[0]
        assert x - diameter // 2 == -38, (x, diameter)
        return opacity, diameter, dot['size'][0]

    final_mark = (255, 36, 24)
    assert check_choice(0) == final_mark
    probe.event(options[1], 7)
    start = check_choice(1)
    assert start == (160, 28, 18)
    probe.frame(40)
    middle = check_choice(1)
    assert all(a < b <= c for a, b, c in zip(start, middle, final_mark))
    probe.event(options[1], 7)
    assert check_choice(1) == middle
    probe.event(options[0], 7)
    assert check_choice(0) == start
    probe.frame(40)
    assert check_choice(0) == middle
    probe.event(options[1], 7)
    assert check_choice(1) == start
    probe.frame(240)
    assert check_choice(1) == final_mark

    bar = next(node for node in probe.nodes.values() if node.get('size') == (284, 13))
    probe.event(row('推进'), 7)
    probe.frame(64)
    assert 0 < bar['value'] < 100
    probe.event(row('归零'), 7)
    for _ in range(100):
        probe.frame()
    assert bar['value'] == 0

    probe.event(row('减少动态效果'), 7)
    probe.event(options[0], 7)
    assert check_choice(0) == final_mark
    probe.event(toggle, 7)
    assert probe.nodes[knob]['style'][7] == 35
    assert not any(entry[1] == 16 for entry in probe.timers.values())
    probe.event(row('减少动态效果'), 7)
    probe.event(toggle, 7)
    assert any(entry[1] == 16 for entry in probe.timers.values())
    page = probe.pages[8]
    probe.call(probe.words(page + (88 if n67 else 92))[0], page)
    assert probe.nodes[knob]['style'][7] == 5
    probe.call(probe.words(page + (96 if n67 else 100))[0], page)
    if n67:
        delete = next(address for address, name in probe.functions.items() if name == 'lv_obj_delete')
        probe.call(delete, root)
    else:
        probe.gui('lvx_object_delete', root, 0, 0, 0)
    assert track not in probe.nodes


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ap', type=Path)
    parser.add_argument('build', type=Path)
    args = parser.parse_args()
    report = json.loads((args.build / 'build-report.json').read_text(encoding='utf-8'))
    ap = args.ap.read_bytes()
    assert report['target_id'] in ('p67-3.101.043', 'n67-3.1.190')
    assert hashlib.sha256(ap).hexdigest() == report['firmware_ap_sha256']
    n67 = report['device_id'] == 'n67'
    if n67:
        probe = N67MotionProbe(ap, report['cube_intake']['packages'][0]['module_path'])
        stage = (args.build / 'assets/n67-stage1.bin').read_bytes()
        assert probe.stage({'n67-stage1.bin': stage}, (args.build / 'assets/chaos_core.n67b').read_bytes())[0] == 0
        probe.phase = 'ui'
        probe.owner(True)
        probe.cpu.mem_write(0x20003000, b'R')
        assert probe.call(probe.words(probe.driver + 12)[0], 0, 0x20003000, 1) == 1
        assert probe.advance() == 1_000_000
    else:
        probe = MotionProbe(ap, report['cube_intake']['packages'][0])
        probe.boot((args.build / 'chaos_core.ko').read_bytes())
    root = probe.mount(1)
    header, = [handle for handle, node in probe.nodes.items()
               if node['parent'] == root and node.get('size') == (72, 72) and node['events']]
    navigation = list(probe.navigation)
    assert probe.nodes[header]['style'][33] == 0
    probe.event(header, 1)
    probe.frame(40)
    assert 0 < probe.nodes[header]['style'][33] < 34
    assert probe.nodes[header]['size'] == (72, 72)
    probe.event(header, 3)
    probe.frame(4_000)
    assert probe.nodes[header]['style'][33] == 0 and probe.navigation == navigation
    label, = [node for node in probe.nodes.values() if node['text'] == '关于']
    target = label['parent']
    callbacks = probe.nodes[target]['events']
    assert {code for _, code, _ in callbacks} == {1, 2, 3, 7, 8}
    original_size = probe.nodes[target]['size']
    base = probe.nodes[target]['style'][32]
    probe.event(target, 1)
    probe.frame(40)
    assert base < probe.nodes[target]['style'][32] < 0xff3e3e3e
    assert probe.nodes[target]['size'] == original_size
    probe.event(target, 8)
    for _ in range(90):
        probe.frame()
    assert probe.nodes[target]['style'][32] == base
    assert all(entry[1] != 16 for entry in probe.timers.values())

    # Lost press reverses feedback without invoking the business click.
    navigation = list(probe.navigation)
    probe.event(target, 1)
    probe.frame(24)
    probe.event(target, 3)
    for _ in range(90):
        probe.frame()
    assert probe.nodes[target]['style'][32] == base
    assert probe.navigation == navigation
    probe.event(target, 7)
    assert probe.navigation[-1] & 0xffff == 2

    # Pausing and destroying the page cancels native animations before deletion.
    probe.event(target, 1)
    timer, entry = next((handle, entry) for handle, entry in probe.timers.items() if entry[1] == 16)
    stale = entry[0]
    page = probe.pages[1]
    probe.ui_phase = True
    probe.call(probe.words(page + (88 if n67 else 92))[0], page)
    assert probe.nodes[target]['style'][32] == base
    assert all(entry[1] != 16 for entry in probe.timers.values())
    probe.call(probe.words(page + (96 if n67 else 100))[0], page)
    if n67:
        delete = next(address for address, name in probe.functions.items() if name == 'lv_obj_delete')
        probe.call(delete, root)
    else:
        probe.gui('lvx_object_delete', root, 0, 0, 0)
    probe.call(stale, timer)
    assert target not in probe.nodes
    check_gallery(probe, n67)
    check_navigation(probe, n67)
    print(report['target_id'] + ' ARM motion: press/release/reversal, lost press, stable hit geometry, '
          'business click, pause/destroy, stale timer rejection, retained switches, selection, '
          'navigation, scroll indicator, progress and reduced motion passed. GUI is modeled.')


if __name__ == '__main__':
    main()
