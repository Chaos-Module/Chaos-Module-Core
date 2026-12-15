"""Check native page navigation and reentry using 4.103.053 ARM instructions."""
import argparse
from pathlib import Path

from p67_v4_firmware import Firmware


def verify(ap):
    m = Firmware(ap)
    page, key, data, param, callbacks = 0x20003000, 0x00CD0003, 0x20004000, 42, 0x20005000
    sent = []
    assert m.call("page_current") == m.call("page_root") == 0
    m.put(0x200EAEC8 + 76, page)
    m.put(page + 20, key)
    m.put(page + 96, 0x20006001)
    m.model(0x0C86B548, lambda pg, arg, *_: sent.append(("stage", pg, arg)))
    m.model(0x0C86A460, lambda *args: sent.append(("switch", *args)))
    m.model(0x0C86927C, lambda pg, *_: sent.append(("notify", pg)))
    m.model(0x20006000, lambda pg, arg, *_: sent.append(("reentry", pg, arg)))
    for unknown in (0, 0x00CD0004, 0x00CE0003):
        m.call("activity_page_goto", unknown, data, param, callbacks)
    m.cpu.mem_write(page + 47, b"\x04")
    m.call("activity_page_goto", key, data, param, callbacks)
    assert not sent
    m.cpu.mem_write(page + 47, b"\x02")
    m.call("activity_page_goto", key, data, param, callbacks)
    assert sent == [("stage", page, data), ("switch", page, param, 0, callbacks), ("notify", page)]
    sent.clear()
    m.call("activity_page_finish", page)
    assert not sent

    # One app, one page. Use the stock top-of-stack lookup, including both
    # linked-list heads and the 16-bit counters used by foreground reentry.
    app_node, page_node, app, observer = 0x20007000, 0x20007100, 0x20007200, 0x20007300
    m.put(0x20116898, 0x00010001, 24, app_node, app_node)
    m.put(app_node, app, 1, 0, 4, page_node, page_node)
    m.put(page_node, page)
    m.put(app + 20, key >> 16)
    assert m.call("page_current") == page and m.call("page_root") == 0
    m.put(page + 0x30, 0xDEADBEEF, 0, 0x20009000)
    assert m.call("page_root") == 0x20009000
    m.put(0x200EB200 + 28, observer)
    m.put(observer + 36, 0x20008001)
    m.model(0x20008000, lambda app_id, *_: sent.append(("app", app_id)))
    m.call("activity_page_goto", key, data, 0, 0)
    assert sent == [("reentry", page, data)]

    def detach(group, node, *_):
        assert (group, node) == (app_node, page_node)
        m.put(0x20116898, 0, 24, 0, 0)
        return page

    m.model(0x0C8699AC, detach)
    m.model(0x0C8AAC0C, lambda *_: sent.append(("begin",)))
    m.model(0x0C8AAC24, lambda *_: sent.append(("end",)))
    m.model(0x0C86A944, lambda pg, *_: sent.append(("teardown", pg)))
    sent.clear()
    m.call("activity_page_finish", page)
    assert m.call("page_current") == m.call("page_root") == 0
    assert sent == [("app", key >> 16), ("begin",), ("teardown", page), ("end",)]
    sent.clear()
    m.model(0x0C8AAD34, lambda ptr, *_: sent.append(m.read(ptr, 32)))
    m.call("activity_page_back")
    assert sent == [bytes(12) + b"\x4b" + bytes(19)]
    print("P67 v4 AP passed composite page lookup, start data, foreground reentry, finish and back dispatch")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
