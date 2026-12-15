"""Run the P67 touch-palm adapter against the v4 screen service and a memory VFS."""
import argparse
from itertools import product
from pathlib import Path

from p67_v4_firmware import Firmware
from p67_v4_rust import load_probe

PROBE = """
#[path = "@CORE@/io.rs"] mod io;
#[path = "@CORE@/touch_palm.rs"] mod palm;
#[no_mangle]
pub extern "C" fn set(value: u32) -> i32 { palm::set(value) }
#[no_mangle]
pub extern "C" fn get() -> i32 { palm::get() }
#[no_mangle]
pub extern "C" fn restore() { palm::restore() }
#[no_mangle]
pub extern "C" fn flush() { palm::flush() }
"""
STATE = 0x20117810
PREF = b"/data/chaos/disable-touch-palm.cfg\0"
STAGE = PREF[:-1] + b".tmp\0"


class Preferences:
    def __init__(self, m):
        self.m = m
        self.saved = self.stage = self.fault = self.fd = None
        self.writes = 0
        for name in ("open", "read", "write", "close", "rename"):
            m.model(m.symbols["nuttx_" + name], getattr(self, name))

    def open(self, path, flags, mode, _):
        assert self.fd is None
        if flags == 1:
            assert self.m.read(path, len(PREF)) == PREF
            if self.saved is None:
                return -2
            self.remaining, self.fd = self.saved, 7
        else:
            assert self.m.read(path, len(STAGE)) == STAGE and (flags, mode) == (0x1026, 0o600)
            self.stage, self.fd = None, 8
        return self.fd

    def read(self, fd, out, count, _):
        assert self.fd == fd == 7 and count > 0
        if self.fault == "read":
            return -5
        if not self.remaining:
            return 0
        self.m.cpu.mem_write(out, self.remaining[:1])
        self.remaining = self.remaining[1:]
        return 1

    def write(self, fd, data, count, _):
        assert self.fd == fd == 8 and count == 1
        self.writes += 1
        if self.fault == "write":
            return -5
        self.stage = self.m.read(data, 1)
        return 1

    def close(self, fd, *_):
        assert fd == self.fd
        self.fd = None
        return -5 if self.fault == "close" else 0

    def rename(self, src, dest, *_):
        assert self.fd is None and self.stage is not None
        assert self.m.read(src, len(STAGE)) == STAGE and self.m.read(dest, len(PREF)) == PREF
        if self.fault == "rename":
            return -5
        self.saved, self.stage = self.stage, None


def verify(ap):
    m = Firmware(ap)
    probe = load_probe(m, PROBE, ["get", "set", "flush", "restore"], platform_modules=["native_modules"])
    assert m.symbols["screen_touch_palm"] == STATE + 0xD2
    files = Preferences(m)
    sent = []
    m.model(0x0CA4EF40, lambda *_: 0)
    m.model(0x0C8F7474, lambda topic, key, arg, _: sent.append((topic, key, arg)))
    wake = []

    def publish(fd, code, arg, _):
        assert (fd, code) == (7, 0x906)
        wake.append(m.read(arg, 1)[0])

    m.model(0x0CA27B7C, publish)
    m.put(STATE + 0x4AC, 7)
    head = STATE + 0xE8
    m.put(head, head)
    for double, slide, extra in product(range(2), repeat=3):
        m.cpu.mem_write(STATE + 0xD0, bytes([double, slide, 1, extra]))
        for disabled in (0, 1, 1, 0):
            m.put(STATE + 0x1C4, 0xAAAAAAAA)
            assert m.call(probe["set"], disabled) == 0
            expected = bytes((double, slide, 1 - disabled, extra))
            assert m.read(STATE + 0xD0, 4) == m.read(STATE + 0x1C4, 4) == expected
            assert m.call(probe["get"]) == disabled
            assert wake[-1] == (double << 1 | slide << 2 | extra)
    assert sent and all(topic == 22 and key in (2, 3, 6) and arg == 0 for topic, key, arg in sent)
    assert not files.writes and m.call(probe["set"], 2) == (-22 & 0xffffffff)
    # A temporary session affects only the effective palm setting.
    session = 0x20008000
    m.put(head, session)
    m.put(session, head)
    m.cpu.mem_write(session + 17, b"\x02")
    assert m.call(probe["set"], 0) == 0
    assert m.read(STATE + 0x1C6, 1) == b"\0" and m.call(probe["get"]) == 0
    m.put(head, head)
    m.call("screen_touch_palm_refresh", 1)
    assert m.read(STATE + 0x1C6, 1) == b"\1"
    for failure in ("write", "close", "rename"):
        files.fault = failure
        m.call(probe["flush"])
        assert files.fd is files.saved is None
    files.fault = None
    m.call(probe["flush"])
    m.call(probe["flush"])
    assert files.saved == b"\0" and files.writes == 4
    for files.saved in (None, b"", b"\2", b"\1\0", b"\1extra"):
        m.call(probe["restore"])
        assert files.fd is None and m.call(probe["get"]) == 0, files.saved
    files.saved = b"\1"
    for files.fault in ("read", "close", None):
        m.call(probe["restore"])
        assert files.fd is None and m.call(probe["get"]) == int(not files.fault)
    print("P67 v4 touch-palm, wake flags, temporary sessions, staged retries and exact preferences passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
