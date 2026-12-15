"""Exercise v4 QuickApp page creation, navigation and lifecycle in the exact AP."""
import argparse
from pathlib import Path

from p67_v4_firmware import Firmware

NODE, PAGES, PAGE, PROXY, LABEL, ICON, PARENT, ROOT, REQUEST = (
    0x20003000 + 0x1000 * i for i in range(9))
ID = 300
OFFSETS = (0x54, 0x5C, 0x68, 0x70)


def setup(m):
    s = m.symbols
    registry = s["theme_registry"]
    table = m.word(registry + 28)
    assert m.word(table + 80) == s["transition_lookup"]
    assert m.word(s["transition_manager"]) == s["transition_page_ops"]
    assert m.word(s["transition_manager"] + 4) == s["transition_actions"]
    assert m.word(s["transition_actions"] + 52) == s["transition_show"]
    assert m.word(s["transition_actions"] + 116) == s["page_current"]
    assert m.read(s["transition_origin"], 1) == b"\x0a"
    sentinel = m.word(registry)
    m.put(sentinel, NODE, NODE)
    m.put(NODE, sentinel, sentinel, 0, LABEL, ICON, ID)
    m.put(NODE + 60, PAGES)
    m.put(PAGES, 1, 0, PAGE)
    m.cpu.mem_write(LABEL, b"Sample\0")
    m.cpu.mem_write(ICON, b"Sample.bin\0")
    m.put(PAGE + 168, 0xDEC0DE)
    m.call(0x0C714B4C, ID, PAGE, LABEL)
    assert m.word(PAGE + 168) == 0xDEC0DE
    assert m.word(PAGE) == s["transition_page_ops"]
    assert m.word(PAGE + 16) == LABEL and m.word(PAGE + 20) == ID << 16
    m.put(PAGE + 4, PROXY)
    stocks = tuple(s["transition_" + name] for name in ("create", "resume", "pause", "destroy"))
    assert tuple(m.word(PAGE + o) for o in OFFSETS) == stocks
    return stocks


def verify(ap):
    m = Firmware(ap)
    s = m.symbols
    stocks = setup(m)
    assert m.call("app_lookup", ID) == NODE
    assert m.call("transition_lookup", ID) == PAGE
    assert m.call("transition_lookup", ID + 1) == 0
    for slot in (NODE + 12, NODE + 60, PAGES, PAGES + 8):
        old = m.word(slot)
        m.put(slot, 0)
        assert m.call("transition_lookup", ID) == 0
        m.put(slot, old)

    trace = []
    origin = s["transition_origin"]
    m.model(0x0C8FCC64, lambda *_: 0)
    m.model(0x0C714C3C, lambda page, arg, *_: trace.append((page, arg)))
    m.model(0x0C86BE30, lambda *args: trace.append((*args, m.read(origin, 1)[0])))
    # Keep the existing activity flags so dispatch only has to open the page.
    m.cpu.mem_write(PAGE + 25, b"\x40")
    for mode in (1, 3, 11, 0, 12):
        m.put(REQUEST + 4, ID << 16, mode, LABEL, 0, s["transition_enter"], 0, 0,
              s["transition_leave"], 0, 0)
        assert m.call(0x0C86D2FC, REQUEST) == 1
        assert trace == [(PAGE, LABEL), (ID << 16, LABEL, REQUEST + 20, REQUEST + 32,
                                         mode if 1 <= mode <= 11 else 10)]
        assert m.read(origin, 1) == b"\x0a"
        trace.clear()

    m.model(0x0CA4EF40, lambda *_: 0)
    m.model(0x0C7144C8, lambda proxy, action, *_: trace.append((proxy, action)))
    m.model(0x1C02927C, lambda parent, *_: ROOT if parent == PARENT else 0)
    m.model(0x0C909258, lambda *_: 0)
    m.model(0x1C02AD14, lambda obj, w, h, _: trace.append((obj, w, h)))
    m.model(0x0C7189E8, lambda info, obj, arg, _: trace.append((info, obj, arg)))
    m.model(0x0C8F7474, lambda *_: 0)
    m.model(0x1C029584, lambda *_: 0)
    m.model(0x0C90EFC4, lambda key, *_: trace.append(("remove", key)))
    m.put(0x200DE530, 0)
    m.call(stocks[0], PAGE, PARENT, LABEL)
    assert trace == [(PROXY, 1), (ROOT, 336, 480), (PROXY + 4, ROOT, LABEL)]
    assert m.word(PROXY + 44) == ROOT and m.read(PROXY + 57, 1) == b"\1"
    for _ in range(2):
        trace.clear()
        m.call(stocks[2], PAGE)
        assert trace == [(PROXY, 4), (PROXY, 6)] and m.read(PROXY + 57, 1) == b"\0"
        m.cpu.mem_write(PROXY + 59, b"\x06")
        m.call(stocks[1], PAGE)
        assert trace[-1] == (PROXY, 3) and m.read(PROXY + 57, 1) == b"\1"
    trace.clear()
    m.call(stocks[3], PAGE)
    assert trace == [(PROXY, 5), (PROXY, 0), ("remove", ID << 16)]
    assert not m.word(PROXY + 44) and m.read(PROXY + 57, 1) == b"\0"
    assert m.call("transition_lookup", ID) == PAGE
    print("P67 v4 AP passed QuickApp registration, navigation modes, child root and lifecycle callbacks")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
