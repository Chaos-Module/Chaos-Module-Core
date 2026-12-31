"""P67 production FPS Cube + Core in the ARM GUI model, not physical FPS."""
import json
import sys
from pathlib import Path
from run_official_cube_checks import MultiCubeProbe


class FpsProbe(MultiCubeProbe):
    # Base mock only returns an event descriptor for DRAW_MAIN_END.
    delete_ok = True
    dot_config = None

    def open(self, pointer, flags):
        if self.name(pointer) == self.dot_config:
            self.handles[72] = (self.dot_config, 0)
            return 72
        return super().open(pointer, flags)

    def create_timer(self, callback, period, context):
        if period == 33:
            h = self.alloc(4)
            self.timers[h] = (callback, period)
            return h
        return super().create_timer(callback, period, context)

    def gui(self, name, a, b, c, d):
        if name == "lv_obj_add_event_cb" and c in (1, 2, 3, 8, 36):
            if c == 36 and not self.delete_ok:
                return 0
            super().gui(name, a, b, c, d)
            return a
        return super().gui(name, a, b, c, d)


def exercise(m, stub, symbols, tap, request, config, build, pkg):
    system = m.node('system')
    stub("display_get_default", lambda: 0x3C010000)
    stub("system_layer", lambda display: system)

    def power(state):
        m.cpu.mem_write(symbols['power_state'], bytes([state]))
        m.tick(150)

    def children(parent):
        return [h for h, n in m.nodes.items() if n['parent'] == parent]

    def handles():
        root, = children(system)
        assert not m.nodes[root]['flags'] & (2 | 16)
        ball, = [h for h in children(root) if m.nodes[h].get('size') == (64, 64)]
        sensor, = [h for h in children(root) if h != ball]
        assert not m.nodes[sensor]['flags'] & (2 | 16)
        assert m.nodes[ball]['flags'] & 2
        assert all(not m.nodes[h]['flags'] & (2 | 16) for h in children(ball))
        return sensor, ball

    def stream(fps):
        sensor, ball = handles()
        for i in range(250):
            if ((i + 1) * fps) // 125 != (i * fps) // 125:
                for _ in range(3):
                    m.event(sensor, 25)
            m.frame(8)
        labels = [m.nodes[h]['text'] for h in children(ball)]
        assert 'FPS' in labels
        value, = [s for s in labels if s != 'FPS']
        assert (abs(int(value) - fps) <= 1 if fps else value == '--'), labels
        print(f'Synthetic {fps} draws/s x 3 tiles: {value} FPS')

    def no_ball():
        assert not children(system)
        assert not any(rate == 8 for _, rate in m.timers.values())

    power(2)
    assert not children(system)
    tap('帧率悬浮球')
    assert not children(system)
    m.delete_ok = False
    tap('显示帧率')
    assert not children(system) and config not in m.files
    m.delete_ok = True
    tap('显示帧率')
    assert m.files.get(config) == bytes([1, 1]), m.files.get(config)
    stream(60)
    sensor, ball = handles()
    assert m.nodes[ball]['style'][7] == 266
    m.pointer = (290, 140)
    m.event(ball, 1)
    m.pointer = (75, 310)
    m.event(ball, 2)
    m.event(ball, 8)
    assert (m.nodes[ball]['style'][7], m.nodes[ball]['style'][8]) == (6, 278)
    assert m.nodes[sensor]['style'][7] == 74
    print('Drag, snap, non-interactive background, failed subscription rollback passed.')
    tap('显示帧率')
    no_ball()
    tap('显示帧率')
    assert m.files[config] == bytes([1, 1])
    # Destroy every mounted app page while keeping the global UI owner alive.
    for ident in (3, 0):
        if ident == 0:
            m.mount(0)
        page = m.pages[ident]
        m.ui_phase = True
        for offset in (92, 100):
            m.call(m.words(page + offset)[0], page)
            handles()
    print('Tools and Chaos Home paused and destroyed; system overlay remained active.')
    for fps in (30, 15, 0):
        stream(fps)
    power(0)
    no_ball()
    power(2)
    stream(50)
    request('disable_request', b'disabled\n')
    no_ball()
    m.files[pkg['inbox'].encode()] = (build / pkg['artifact']).read_bytes()
    assert m.advance() == 1_000_000
    request('load_request', b'active\n')
    stream(60)
    # Mount the actual second Cube on the very same system layer. Unloading
    # the FPS owner must not delete its sibling or the sibling's timer.
    packages = json.loads((build / 'build-report.json').read_bytes())['cube_intake']['packages']
    dot = next(p for p in packages if p['id'] == 'floating_dot')
    m.dot_config = (dot['settings_directory'] + '/config.bin').encode()
    m.files[m.dot_config] = bytes([1, 2, 2, 0, 3, 1])
    m.files[dot['inbox'].encode()] = (build / dot['artifact']).read_bytes()
    assert m.advance() == 1_000_000
    request('load_request', b'active\n', dot)
    objects = children(system)
    assert len(objects) == 2, objects
    ring, = [h for h in objects if m.nodes[h].get('size') == (48, 48)]
    request('disable_request', b'disabled\n')
    assert children(system) == [ring] and any(rate == 33 for _, rate in m.timers.values())
    assert not any(rate == 8 for _, rate in m.timers.values())
    request('disable_request', b'disabled\n', dot)
    no_ball()
    print('FPS and Floating Dot coexist; independent timer and tree teardown passed.')
    print('Screen off/wake, owner disable, private setting restore and timer cleanup passed.')


if __name__ == '__main__':
    from run_appearance_checks import check
    check(Path(sys.argv[1]).read_bytes(), Path(sys.argv[2]), 'fps_meter')
