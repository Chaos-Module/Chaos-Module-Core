"""Resolve pointer and theme targets through the real v4 foreground page stack."""
import argparse
from pathlib import Path
import struct
from p67_v4_firmware import Firmware
from p67_v4_rust import load_probe

PROBE = """
mod app { pub fn app_id() -> u16 { 205 } }
#[path = "@CORE@/platform/p67_transitions"]
mod transitions {
    mod foreground;
    mod memory;
    #[no_mangle]
    pub unsafe extern "C" fn current(out: *mut [u32;4]) -> u32 {
        out.write(foreground::cursor_page());
        foreground::foreground_resource_root()
    }
}
"""
DISPLAY = """
pub mod p67_display {
    pub fn showing_dial() -> bool {
        unsafe { (crate::generated_symbols::SYMBOLS.dial_visible as *const u8).read_volatile() == 1 }
    }
}
"""


def verify(ap):
    m = Firmware(ap)
    entry = load_probe(m, PROBE, ["current"], platform_extra=DISPLAY)["current"]
    app_node, page_node, app, page, out, root = (0x20004000 + i*256 for i in range(6))

    def check(expected, *key):
        assert m.call(entry, out) == expected
        assert struct.unpack("<4I", m.read(out, 16)) == (key or (0,)*4)

    check(0)
    m.put(0x20116898, 0x00010001, 24, app_node, app_node)
    m.put(app_node, app, 1, 0, 4, page_node, page_node)
    m.put(page_node, page)
    m.put(page + 48, 0xDEADBEEF, 0, root)
    for app_id in (0, 16, 205, 300, 0xFFFF):
        key = app_id << 16 | 3
        m.put(app + 20, app_id)
        m.put(page + 20, key)
        for visible in (1, 0):
            m.cpu.mem_write(m.symbols["dial_visible"], bytes((visible,)))
            check(root if app_id == 300 else 0, page, key, root, int(app_id == 16 and visible))
    m.put(app + 20, 301)
    key = 301 << 16 | 4
    m.put(page + 20, key)
    m.put(root + 44, 1)
    check(0, page, key, root, 0)
    for invalid in (0, 8, root+1, 0xFFFFFFFC, 0x2015FFFC):
        m.put(page+56, invalid)
        check(0, page, key, 0, 0)
    m.put(page + 56, root + 128)
    check(root+128, page, key, root+128, 0)
    m.cpu.mem_write(page+47, b"\x04")
    check(0)
    m.put(page_node, 0xFFFFFFF0)
    check(0)
    print("P67 v4 pointer and theme passed foreground reentry, visibility, malformed roots and teardown")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
