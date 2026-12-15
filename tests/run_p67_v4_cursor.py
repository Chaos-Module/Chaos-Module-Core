"""Verify the native v4 input, timer and arc contracts on the exact P67 AP."""
import argparse
from pathlib import Path

from p67_v4_firmware import Firmware


class Input:
    HEAD, TIMERS = 0x20101354, 0x20101388
    DISPLAY, NODE, TIMER, READER = 0x20002000, 0x20003000, 0x20004000, 0x20005000
    FINGER = 0x20006000

    def __init__(self, m):
        self.m = m
        self.allocations = []
        self.now = 1000
        self.have_timer = True
        m.put(0x20101320, self.DISPLAY)
        m.put(self.HEAD, 0x16C, self.FINGER, self.FINGER)
        m.put(self.FINGER, 1)
        m.put(self.FINGER + 0x24, self.DISPLAY)
        m.put(self.TIMERS, 24)
        m.model(0x1C0696D8, lambda *_: self.now)
        m.model(0x1C0616B8, self.alloc)

    def alloc(self, head, *_):
        self.allocations.append(head)
        if head == self.HEAD:
            # Real list traversal and node stride, modeled allocation.
            self.m.cpu.mem_write(self.NODE, b"\xAA" * 0x16C)
            self.m.put(head+4, self.NODE)
            self.m.put(self.NODE+0x16C, 0, self.FINGER)
            self.m.put(self.FINGER+0x16C, self.NODE, 0)
            return self.NODE
        assert head == self.TIMERS
        return self.TIMER if self.have_timer else 0

    def scan(self, pressed):
        # Stop just before native event dispatch and inspect the consumed state.
        self.now += 20
        self.m.call("pointer_scan", self.TIMER, end=0x1C0542AA)
        assert self.m.read(self.NODE + 12, 1) == bytes([pressed])
        assert self.m.word(0x20101360) == self.NODE


def devices(m):
    v = Input(m)
    n, t = v.NODE, v.TIMER
    assert m.call("pointer_create") == n
    assert v.allocations == [v.HEAD, v.TIMERS]
    assert (m.word(n + 0x24), m.word(n + 0x28)) == (v.DISPLAY, t)
    assert [m.word(t + i) for i in (0, 4, 8, 12)] == [8, v.now, m.symbols["pointer_scan"], n]
    assert m.call("pointer_next", 0) == n
    assert m.call("pointer_next", n) == v.FINGER
    assert m.call("pointer_next", v.FINGER) == 0
    m.call("pointer_type", n, 1)
    assert m.read(n, 1) == b"\x01"
    m.call("pointer_reader", n, v.READER | 1)
    assert m.word(n + 4) == v.READER | 1 and m.word(n + 8) == 0
    for period in (20, 1000, 20):
        before = m.read(t + 4, 20)
        m.call("pointer_period", t, period)
        assert m.word(t) == period and m.read(t + 4, 20) == before

    def read(p, packet, *_):
        assert p == n and m.read(packet, 36) == bytes(36)
        m.put(packet, 160, 240)
        m.cpu.mem_write(packet + 18, bytes([pressed]))

    m.model(v.READER, read)
    for pressed in (0, 1, 0):
        v.scan(pressed)
    m.put(0x20101364, 0x20007000)
    m.put(n+0x7C, 0x20007000)
    m.call("pointer_reset", n, 0)
    assert m.word(0x20101364) == 0 and m.word(n+0x7C) == 0
    m.call("pointer_timer_pause", t)
    assert m.read(t+20, 1) == b"\x03"
    m.call("pointer_reader", n, 0)
    m.call("pointer_type", n, 0)
    assert m.word(n+4) == 0 and m.read(n, 1) == b"\0"
    m.call("pointer_timer_resume", t)
    assert m.read(t+20, 1) == b"\x02"


def arc(m):
    parent, obj = 0x20008000, 0x20008100
    cls = m.symbols["cursor_arc_class"]
    assert m.read(m.word(cls + 20), 4) == b"arc\0"
    assert (m.word(cls + 32) >> 4) == 0x68
    m.model(0x1C029684, lambda kind, p, *_: obj if (kind, p) == (cls, parent) else 0)
    init = []
    m.model(0x1C029778, lambda p, *_: init.append(p))
    assert m.call("cursor_arc_create", parent) == obj and init == [obj]
    for pc in (0x1C029298, 0x1C029344, 0x1C02CEAC):
        m.model(pc, lambda *_: None)
    m.call(m.word(cls+4), cls, obj)
    assert [m.word(obj+off) for off in range(0x34, 0x48, 4)] == [
        0, 0x43070000, 0x43870000, 0x43070000, 0x42340000]


def verify(ap):
    m = Firmware(ap)
    devices(m)
    arc(m)
    print("P67 v4 native pointer creation, traversal, 36-byte scan, reset, timers and arc passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
