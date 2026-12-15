"""Verify native home preparation, panel structure and routing on the v4 AP."""
import argparse
from pathlib import Path
from p67_v4_firmware import Firmware


def requests(m):
    s = m.symbols
    assert m.word(s["home_request_slot"]) == s["home_request"]
    assert m.word(s["home_scene"] + 20) == 0x100000
    assert m.word(s["home_notifications"] + 20) == 0x140001
    assert m.word(s["home_scene"] + 84) == 0x0C6AFE85
    assert m.word(s["home_notifications"] + 84) == 0x0C6F0C35
    for token in (0, 0x20005000, 0x20005000, 0x20005100, 0):
        m.put(s["home_dial_id"], token)
        assert m.call(0x0C82D42C) == token
    calls = []

    def find(name, *_):
        assert m.read(name, 38).split(b"\0")[0] == b"com.xiaomi.miwear.home/page_main"
        calls.append("find")
        return s["home_scene"]

    def send(request, *_):
        assert m.read(m.word(request + 16), 24).split(b"\0")[0] == b"com.xiaomi.miwear.home"
        calls.append([m.word(request + i) for i in (20, 32)])

    m.model(0x0C8A3D88, find)
    m.model(0x0C6B475C, lambda animate, *_: calls.append(animate))
    m.model(0x0C86D3A8, send)
    for animation in (0, 1):
        calls.clear()
        m.call("home_prepare", animation)
        m.call("home_request", animation)
        assert calls == ["find", animation, [0, 0] if animation else [0x0C871E21, 0x0C871E51]]


def panels(m, *, scroll=None):
    s = m.symbols
    next_obj = 0x20013000
    scene = 0x20012000
    objects = {}
    positions = {}

    def allocate(cls, parent, *_):
        nonlocal next_obj
        obj = next_obj
        next_obj += 0x100
        m.put(obj, cls, parent)
        objects.setdefault(parent, []).append(obj)
        return obj

    def position(obj, value, *_):
        positions[obj] = value

    m.model(0x1C029684, allocate)
    for leaf in (0x1C029778, 0x0C6AF20C, 0x002C4738, 0x1C02AD14, 0x1C029344, 0x1C029298,
                 0x002C6C0C, 0x002C5A18, 0x002C5A44, 0x1C02D350, 0x1C02D36C, 0x1C02EE98,
                 0x0C6B402C, 0x1C053324):
        m.model(leaf, lambda *_: 0)
    m.model(0x1C02ACA4, position)
    m.model(0x1C02ACDC, position)
    m.call(0x0C6B435C, scene)
    table = s["home_panel_table"]
    assert m.word(s["home_box_class"]) == s["home_page_class"]
    assert not m.call("home_scrolling")
    parent = m.call(0x0C6B54D0)
    assert parent == objects[scene][0] == m.word(s["home_cross_root"])
    for i, getter in enumerate((0x0C6B550C, 0x0C6B5520, 0x0C6B5534, 0x0C6B5548)):
        record = table + 20*(3-i)
        panel, content = m.word(record), m.word(record + 12)
        assert panel == m.call(getter) and m.word(panel + 24) == i
        assert m.word(panel) == m.word(content) == s["home_page_class"]
        assert m.word(panel+4) == parent and m.word(content+4) == panel
        assert positions[content] == (0, 480, 0, 336)[i]
        if i < 2:
            assert content == m.call(0x0C6B54E4 + 20*i)
        parent = objects[panel][1]
    assert m.call(0x0C6B54BC) == parent == m.word(s["home_dial_host"])
    if scroll is not None:
        m.model(0x1C02EF70, lambda panel, *_: int(panel in scroll))
        return objects
    for i in range(4):
        busy = m.word(table + 20*i)
        seen = []
        # Each pass ends on the first scrolling panel, in top-to-right order.
        if not i:
            m.model(0x1C02EF70, lambda panel, *_: seen.append(panel) or int(panel == busy))
        assert m.call("home_scrolling") == 1
        assert seen == [m.word(table + 20*n) for n in range(3, i-1, -1)]
    return objects


def verify(ap):
    m = Firmware(ap)
    requests(m)
    panels(m)
    print("P67 v4 AP passed native home routing, page keys, nested cross view and four panel directions")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
