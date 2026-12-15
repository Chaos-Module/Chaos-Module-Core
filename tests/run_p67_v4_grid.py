"""Verify the embedded launcher, layout data and edit lifecycle in the v4 AP."""
import argparse
from pathlib import Path
import struct

from p67_v4_firmware import Firmware


GRID, ROOT, BUTTON, GHOST, META = (0x20004000, 0x20005200, 0x20005300, 0x20005400, 0x20005500)


def construct(m):
    cls = m.symbols["launcher_grid_class"]
    assert [m.word(cls + off) for off in (4, 8, 12)] == [
        m.symbols[f"launcher_grid_{name}"] for name in ("ctor", "dtor", "event")]
    assert (m.word(cls + 32) >> 4) & 0xFFFF == 0x8F0
    assert (m.word(cls + 24), m.word(cls + 28)) == (336, 480)
    calls = []
    m.put(GRID, cls, ROOT)
    m.put(GRID + 0x8F0, 0xC0FFEE)
    m.model(0x1C0733B8, lambda *_: GHOST)
    m.model(0x1C066038, lambda size, *_: META if size == 28 else 0)
    m.model(0x1C057FBC, lambda cb, *_: calls.append(cb) or 11)
    for addr in (0x0C89E70C, 0x0C89E8CC, 0x0C89E7DC, 0x1C0303F8, 0x1C030660,
                 0x002C6C0C, 0x1C029344, 0x002C4738, 0x002C59FC, 0x1C02AF04,
                 0x002C578C, 0x1C02D300):
        m.model(addr, lambda *_: None)
    m.call("launcher_grid_ctor", cls, GRID, limit=100000)
    assert m.word(GRID + 0x8B4) == GHOST and m.word(GHOST + 0x18) == META
    assert m.word(GRID + 0x8C0) == 3 and m.word(GRID + 0x8F0) == 0xC0FFEE
    assert calls == [m.symbols["launcher_commit_rects"]]
    return [struct.unpack("<126f", m.read(GRID + offset, 504)) for offset in (0xA4, 0x29C)]


def verify(ap):
    m = Firmware(ap)
    normal, edit = construct(m)
    for i in range(21):
        row, col = divmod(i, 3)
        for table, is_edit in ((normal, False), (edit, True)):
            x = (0, (56, 168, 280)[col])
            y = (104 / 73, -112 if is_edit else -48)
            scale = (0, 256)
            if not is_edit and row >= 4:
                x = ((6/73, 32), (0, 168), (-8/73, 312) if row == 4 else (-4/73, 292))[col]
                y = (80/73, 48) if row == 4 else (52/73, 188)
                scale = (-1.6, 844.8) if row == 4 else (-16/13, 679.384615)
            for offset, pair in zip((0, 42, 84), (x, y, scale)):
                for k, expected in enumerate(pair):
                    assert abs(table[offset + i*2 + k] - expected) < 0.0001
    for mode in (1, 2, 3, 0x10001, 0x10002, 1):
        m.call(0x0C6CECD8, GRID, mode)
        assert m.word(GRID + 0x8C0) == mode
        assert m.call(0x0C6CF5B0, GRID) == int(mode >= 65536)
    m.model(0x1C029298, lambda *_: None)
    m.call(0x0C6CEDC8, GRID, BUTTON)
    assert m.call(0x0C6CEE00, GRID) == m.word(GRID + 0x7C) == BUTTON
    animation = 0x20005600
    m.put(animation, GHOST)
    m.put(animation + 28, GRID)
    m.put(GRID + 0x8DC, 2)
    for pending in (1, 0, 0):
        m.cpu.mem_write(META + 19, b"\x01")
        m.call(0x0C6CFBB0, animation)
        assert m.word(GRID + 0x8DC) == pending and m.read(META + 19, 1) == b"\0"

    # Rebind the two siblings cached during the previous launcher session.
    vm, cache, parent, attrs, items = (0x20006000 + 256*i for i in range(5))
    m.put(vm + 0x54, *([0x20007001] * 8))
    m.put(ROOT + 4, parent)
    m.put(cache + 8, attrs)
    m.put(attrs, items)
    m.put(items, GRID, BUTTON)
    m.put(attrs + 0x34, 2)
    m.put(0x20108EC8 + 8, cache)
    m.put(0x20108EC8 + 56, 0x20007500)
    moved, deleted = [], []
    for addr in (0x0CA4EF40, 0x002C5760, 0x1C02AD14, 0x002C6C88, 0x1C05F960,
                 0x0C6C9394, 0x20007000):
        m.model(addr, lambda *_: None)
    m.model(0x0C6C933C, lambda *_: vm)
    m.model(0x1C02F950, lambda obj, dest, *_: moved.append((obj, dest)))
    m.model(0x1C02F83C, lambda obj, *_: deleted.append(obj))
    m.call(0x0C6CBC70, ROOT)
    assert moved == [(GRID, ROOT), (BUTTON, ROOT)]
    assert m.word(m.symbols["launcher_root_slot"]) == ROOT
    assert m.word(m.symbols["launcher_grid_slot"]) == GRID
    assert m.read(0x20108EC8 + 53, 1) == b"\x01"
    m.call(0x0C6CBC04)
    assert m.word(m.symbols["launcher_root_slot"]) == m.word(m.symbols["launcher_grid_slot"]) == 0
    assert m.read(0x20108EC8 + 53, 1) == b"\0"
    m.model(0x0C390D98, lambda *_: None)
    m.call("launcher_grid_dtor", m.symbols["launcher_grid_class"], GRID)
    assert deleted == [0x20007500, GHOST] and m.word(GRID + 0x8B4) == 0
    print("P67 v4 AP passed launcher rebind, 252 curve words, layout modes, pending animations and cleanup")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
