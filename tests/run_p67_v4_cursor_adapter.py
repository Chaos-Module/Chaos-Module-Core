"""Run the production v4 pointer adapter and the original AP input scanner together."""
import argparse
from pathlib import Path

from p67_v4_firmware import Firmware
from p67_v4_rust import load_probe
from run_p67_v4_cursor import Input

PROBE = '''
use crate::generated_symbols::SYMBOLS;
use core::ffi::c_void;
#[path = "@CORE@/platform/p67_display/cursor.rs"] mod cursor;
fn data_range(p: usize, n: usize) -> bool {
    p & 3 == 0 && p >= 0x20000000 && p.checked_add(n).is_some_and(|v| v <= 0x20200000)
}
mod motion {
    pub unsafe fn forget_tree(_: *mut core::ffi::c_void) { unreachable!() }
}
unsafe fn ioctl(_: i32, _: u32, _: usize) -> i32 { unreachable!() }
unsafe extern "C" fn sample(_: u32, data: *mut c_void) {
    let mut p = cursor::Packet::default();
    p.x = 168;
    p.y = 240;
    p.state = 1;
    data.cast::<cursor::Packet>().write_unaligned(p);
}
#[no_mangle]
pub unsafe extern "C" fn start() -> u32 { cursor::create(sample).unwrap_or(0) }
#[no_mangle]
pub unsafe extern "C" fn stop(input: u32) { cursor::destroy(input); }
#[no_mangle]
pub unsafe extern "C" fn contact(input: u32) -> bool { cursor::touching(input) }
'''


def setup(ap):
    m = Firmware(ap)
    v = Input(m)
    test = load_probe(m, PROBE, ["start", "stop", "contact"], shared_ui=True)
    return m, v, test


def verify(ap):
    m, v, test = setup(ap)
    n, t = v.NODE, v.TIMER
    m.put(0x20101320, 0)
    assert m.call(test["start"]) == 0 and not v.allocations
    m.put(0x20101320, v.DISPLAY)
    for _ in range(10):
        assert m.call(test["start"]) == n
        assert m.call(test["start"]) == 0
        assert m.read(n, 1) == b"\x01" and m.word(n+4) & 1 and m.word(n+8) == 0
        assert m.word(t) == 20 and m.read(t+20, 1) == b"\x02"
        assert v.allocations == [v.HEAD, v.TIMERS]
        v.scan(1)
        for pressed in (1, 0):
            m.put(v.FINGER+12, pressed)
            assert m.call(test["contact"], n) == pressed
        m.call(test["stop"], v.FINGER)
        assert m.word(n+4) != 0
        m.call(test["stop"], n)
        assert m.read(n, 1) == b"\0" and m.word(n+4) == 0
        assert m.read(t+20, 1) == b"\x03"
    for cell, bad in ((t+8, 0x20002301), (t+12, v.FINGER), (v.HEAD+4, v.FINGER),
                      (n+4, 0x20002301), (n+0x28, 0xFFFFFFFC), (n+0x24, 0)):
        before = m.word(cell)
        m.put(cell, bad)
        assert m.call(test["start"]) == 0
        assert m.word(cell) == bad and m.read(t+20, 1) == b"\x03"
        m.put(cell, before)
    assert m.call(test["start"]) == n
    m.put(n+4, 0x20002301)
    m.call(test["stop"], n)
    assert m.word(n+4) == 0x20002301  # do not unbind another owner
    m, v, test = setup(ap)
    v.have_timer = False
    for _ in range(10):
        assert m.call(test["start"]) == 0
    assert v.allocations == [v.HEAD, v.TIMERS] and m.word(n+4) == 0
    print("P67 v4 Rust cursor passed ten cycles, contact, stale handles and failed timer allocation")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
