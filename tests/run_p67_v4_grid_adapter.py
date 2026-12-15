"""Exercise production grid ownership against stock v4 constructor output."""
import argparse
from pathlib import Path

from p67_v4_firmware import Firmware
from p67_v4_rust import load_probe
from run_p67_v4_grid import construct, GRID, ROOT, GHOST, BUTTON


PROBE = """
mod cube_runtime {
    pub fn live_owner(id: u32) -> bool { id == 7 }
    pub fn service_owner(id: u32) -> bool { id == 7 }
    pub fn valid_handler(id: u32, f: usize) -> bool { id == 7 && f != 0 }
}
#[path = "@CORE@/platform/p67_display"]
mod display {
    use crate::generated_symbols::SYMBOLS;
    pub mod grid;
    #[path = "@CORE@/platform/p67_display/theme"]
    mod theme {
        use crate::generated_symbols::SYMBOLS as S;
        fn valid(p: u32, bytes: usize) -> bool { super::data_range(p as usize, bytes) }
        unsafe fn word(p: u32, off: u32) -> u32 { ((p + off) as *const u32).read_volatile() }
        mod registry;
        #[no_mangle]
        pub unsafe extern "C" fn source(id: u32) -> u32 { registry::original(id).unwrap_or(0) }
    }
    #[no_mangle]
    pub unsafe extern "C" fn app_id(icon: u32) -> u32 { grid::app_id(icon) }
    pub fn power() -> u8 { unsafe { (SYMBOLS.power_state as *const u8).read_volatile() } }
    pub fn data_range(p: usize, n: usize) -> bool {
        p & 3 == 0 && p >= 0x20000000 && p.checked_add(n).is_some_and(|v| v <= 0x20200000)
    }
    pub unsafe fn launcher_root() -> *mut core::ffi::c_void {
        let g = (SYMBOLS.launcher_grid_slot as *const u32).read_volatile();
        if !grid::matches_grid(g) { return core::ptr::null_mut(); }
        (SYMBOLS.launcher_root_slot as *const u32).read_volatile() as _
    }
    pub mod home {
        pub fn launcher_still() -> bool { true }
        pub fn count(_: u32) -> u32 { unreachable!() }
        pub fn child(_: u32, _: u32) -> u32 { unreachable!() }
        pub fn rect(_: u32) -> (i32, i32, i32, i32) { unreachable!() }
        pub fn flags(_: u32) -> u32 { unreachable!() }
    }
    #[no_mangle]
    pub unsafe extern "C" fn button(g: u32) -> u32 { grid::style_button(g) }
    #[no_mangle]
    pub unsafe extern "C" fn mode(g: u32) -> u32 { grid::mode(g) }
}
#[no_mangle]
pub unsafe extern "C" fn register(id: u32, table: *const f32) -> i32 {
    display::grid::register(id, table, None)
}
#[no_mangle]
pub unsafe extern "C" fn poll() { display::grid::poll(); }
"""


def icons(m, test):
    icon, attrs, events, desc, node, other = [0x20008000 + 256*i for i in range(6)]
    m.put(icon + 8, attrs)
    m.put(attrs + 12, events, 2, 4, 4)
    m.put(events, desc, desc + 16)
    m.put(desc, 0x20000101, 2, 4, 0, m.symbols["launcher_icon_click"], 0x12340045, 4)
    for code, expected in ((4, 69), (0x7FFF, 69), (39, 0)):
        m.put(desc + 24, code)
        assert m.call(test["app_id"], icon) == expected
    m.put(attrs + 16, 33)
    assert m.call(test["app_id"], icon) == m.call(test["app_id"], GHOST) == 0
    sentinel = m.word(m.symbols["theme_registry"])
    m.put(sentinel, node, other)
    m.put(other, sentinel, node, 0, 0xDEADBEEF, 69, 23)
    m.put(node, other, sentinel, 0, 0xDEADBEEF, 0x20009C00, 0xABCD0045)
    assert m.call("app_lookup", 69) == node
    assert m.call(test["source"], 69) == m.word(node + 16)
    assert m.call(test["source"], 86) == 0
    m.put(other + 4, other)
    assert m.call(test["source"], 69, limit=100000) == 0
    m.put(other + 4, 0xFFFFFFFC)
    assert m.call(test["source"], 69) == 0


def verify(ap):
    m = Firmware(ap)
    construct(m)
    test = load_probe(m, PROBE, ["button", "mode", "register", "poll", "source", "app_id"])
    icons(m, test)
    m.put(m.symbols["launcher_root_slot"], ROOT)
    m.put(m.symbols["launcher_grid_slot"], GRID)
    m.put(m.symbols["power_state"], 2)
    m.put(GRID + 0x7C, BUTTON)
    assert m.call(test["button"], GRID) == BUTTON
    assert m.call(test["mode"], GRID) == 3
    table = 0x20007000
    original = m.read(GRID + 0xA4, 1008)
    changed = bytearray(original[:504])
    changed[4:8] = (0x42840000).to_bytes(4, "little")
    m.cpu.mem_write(table, bytes(changed))
    refresh = []
    m.model(m.symbols["obj_get_style_value"], lambda *_: 11)
    m.model(m.symbols["launcher_grid_refresh"], lambda p, *_: refresh.append(p))
    m.model(m.symbols["grid_invalidate"], lambda *_: None)
    m.model(m.symbols["launcher_commit_rects"], lambda *_: None)
    register, poll = test["register"], test["poll"]
    m.put(GRID + 0x8C0, 1)
    assert m.call(register, 9, table) == 0xFFFFFFF3
    assert m.call(register, 7, table + 1) == 0xFFFFFFEA
    assert m.call(register, 7, table, limit=100000) == 0
    assert m.read(GRID + 0xA4, 1008) == changed + original[504:] and refresh == [GRID]
    m.put(GRID + 0x8C0, 0x10001)
    m.call(poll, limit=100000)
    assert m.read(GRID + 0xA4, 1008) == original[:504] + changed and refresh == [GRID]
    m.put(GRID + 0x8C0, 2)
    m.call(poll, limit=100000)
    assert m.read(GRID + 0xA4, 1008) == original and refresh == [GRID] * 2
    m.put(GRID + 0x8C0, 1)
    m.put(GRID + 0x8DC, 1)
    m.call(poll, limit=100000)
    assert m.read(GRID+0xA4, 504) == changed and refresh == [GRID] * 2
    m.put(GRID + 0x8DC, 0)
    m.call(poll, limit=100000)
    assert refresh == [GRID] * 3
    assert m.call(register, 7, 0, limit=100000) == 0
    assert m.read(GRID + 0xA4, 1008) == original and refresh == [GRID] * 4
    m.put(GRID + 0xA8, 0x7FC00000)
    assert m.call(register, 7, table, limit=100000) == 0
    assert m.word(GRID + 0xA8) == 0x7FC00000 and refresh == [GRID] * 4
    assert m.word(GRID + 0x8B4) == GHOST
    print("P67 v4 Rust grid passed stock recognition, edit, restore, busy animation and foreign table guard")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
