"""ARM Cube + Core test. LVGL input and uORB devices are modeled at their ABI."""
import struct


def exercise(m, stub, symbols, word, tap, request, config_open):
    display, layer = m.alloc(512), m.node("system")
    indev, timer, finger, out = m.alloc(256), m.alloc(24), m.alloc(256), m.alloc(24)
    live, opened, closed, deleted, reset, arcs, redraw = [], [], [], [], [], [], []
    pending = []
    rotation = [0]
    fail_open = [False]
    word(finger, 1)
    word(finger + 0x24, display)
    word(symbols["power_state"], 2)

    def create():
        word(indev + 0x24, display)
        word(indev + 0x28, timer)
        word(timer, 33)
        return indev

    def arc(p):
        node = m.node("arc", p)
        word(node, symbols["cursor_arc_class"])
        arcs.append(node)
        return node

    def listen(p, h, code, data):
        m.nodes[p]["events"].append((h, code, data))
        return 1

    def start(p, flags, mode):
        if m.name(p) != b"/dev/uorb/sensor_gyro0":
            return config_open(p, flags, mode)
        assert flags & 0x40 and m.ui_phase
        opened.append(m.milliseconds)
        return -19 if fail_open[0] else 96

    def read(fd, dst, n):
        if fd != 96:
            return m.read(fd, dst, n)
        assert n == 24 and m.ui_phase
        if not pending:
            return -11
        b = pending.pop(0)
        m.cpu.mem_write(dst, b)
        return len(b)

    def ioctl(fd, cmd, value):
        assert (fd, cmd, value) == (96, 0xA81, 20000)
        return 0

    def close(fd):
        return (closed.append(fd) or 0) if fd == 96 else m.close(fd)

    def clock(clock_id, p):
        assert clock_id in (0, 1)
        return m.clock_gettime(0, p)

    stub("nuttx_open", start)
    stub("nuttx_read", read)
    stub("nuttx_close", close)
    stub("nuttx_ioctl", ioctl)
    stub("nuttx_clock_gettime", clock)
    stub("system_layer", lambda d: layer)
    stub("display_get_default", lambda: display)
    stub("display_get_rotation", lambda d: rotation[0])
    stub("pointer_create", create)
    stub("pointer_type", lambda d, v: word(d, v) or 0)
    stub("pointer_reader", lambda d, f: live.append((d, f)) or 0)
    stub("pointer_next", lambda d: finger if d == 0 else indev if d == finger else 0)
    stub("pointer_delete", lambda d: deleted.append(d) or 0)
    stub("pointer_reset", lambda d, obj: reset.append((d, obj)) or 0)
    stub("cursor_arc_create", arc)
    stub("lv_obj_add_event_cb", listen)
    stub("home_style_set", lambda p, k, v, part: m.nodes[p]["style"].update({k: v}) or 0)
    stub("surface_invalidate", lambda p: redraw.append(p) or 0)

    def frame(gx=0.0, gy=0.0, count=1, repeat=False, delay=20):
        m.milliseconds += delay
        for j in range(count):
            us = (m.milliseconds * 1000 + j) if not repeat else 1
            pending.append(struct.pack("<QfffI", us, gx, gy, 0, 0))
        m.ui_phase = True
        m.cpu.mem_write(out, b"\xff" * 24)
        m.call(live[-1][1], indev, out)
        m.ui_phase = False
        x, y, key, button, enc, down, more, tail = struct.unpack(
            "<iiIIhBBI", m.cpu.mem_read(out, 24)
        )
        assert key == button == enc == more == 0 and tail == 0xFFFFFFFF
        return x, y, down

    def children(obj):
        return [id for id, n in m.nodes.items() if n["parent"] == obj]

    def sweep():
        return struct.unpack("<f", m.cpu.mem_read(arcs[-1] + 60, 4))[0]

    assert not live and not opened
    tap("启用")
    m.tick(150)
    assert len(live) == 1 and live[0][0] == indev and m.words(timer) == (20,)
    assert not any(rate == 20 for _, rate in m.timers.values())
    cursor, = children(layer)
    circle, dot = children(cursor)
    assert circle == arcs[-1] and m.nodes[circle]["size"] == (48, 48)
    assert m.nodes[dot]["size"] == (20, 20)
    assert m.nodes[circle]["style"][80] == 4 and m.nodes[dot]["style"][48] == 2
    for _ in range(23):
        assert not frame()[2]
    assert m.nodes[dot]["style"][32] & 0xFFFFFF == 0xF5B942
    assert sweep() == 90 and len(redraw) == 1
    assert frame() == (168, 240, 0)
    assert m.nodes[dot]["style"][32] & 0xFFFFFF == 0xFFFFFF
    for _ in range(22):
        assert not frame()[2]
    assert 260 < sweep() < 270
    for _ in range(22):
        assert not frame()[2]
    assert frame() == (168, 240, 1) and sweep() == 450
    assert not reset
    word(finger + 12, 1)
    assert not frame()[2] and reset == [(indev, 0)]
    word(finger + 12, 0)
    for _ in range(15):
        p = frame(gy=8.0)
        if p[2]:
            break
    assert p == (84, 240, 1)
    assert frame()[0] > 84
    assert not frame(count=8)[2] and len(reset) == 2
    assert not frame(gy=float("nan"))[2]
    # Prolonged replay of an old timestamp cannot arm a new dwell.
    for _ in range(102):
        assert not frame(repeat=True)[2]
    assert closed == [96]
    fail_open[0] = True
    for _ in range(100):
        assert not frame(count=0)[2]
    assert len(opened) == 2
    fail_open[0] = False
    for _ in range(101):
        assert not frame(count=0)[2]
    assert len(opened) == 3
    word(symbols["power_state"], 0)
    assert not frame(count=0)[2]
    assert m.words(timer) == (1000,) and m.nodes[cursor]["flags"] & 1
    assert len(closed) == 2
    word(symbols["power_state"], 2)
    assert not frame(delay=1000)[2] and m.words(timer) == (20,)
    assert not m.nodes[cursor]["flags"] & 1
    rotation[0] = 2
    for _ in range(100):
        assert not frame(gx=2.0)[2] and sweep() == 90
    assert frame() == (167, 239, 0)
    # Deleting the parent from outside the service must disarm, then rebuild.
    m.event(cursor, 36)
    m.gui("lvx_object_delete", cursor, 0, 0, 0)
    assert not frame(count=0)[2]
    m.tick(150)
    assert len(live) == 2 and len(children(layer)) == 1 and deleted == [indev]
    assert not frame()[2]
    tap("启用")
    m.tick(150)
    assert len(deleted) == 2 and not children(layer)
    assert len(closed) == len(opened) - 1
    tap("启用")
    m.tick(150)
    assert not frame()[2]
    request("disable_request", b"disabled\n")
    m.tick(150)
    assert len(deleted) == 3 and not children(layer)
    print("ARM P67: 20 ms indev, continuous arc, contact, stale/backlog, retry, sleep, rotation, teardown passed.")
