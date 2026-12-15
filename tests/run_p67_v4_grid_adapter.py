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


def verify(ap):
    m = Firmware(ap)
    construct(m)
    test = load_probe(m, PROBE, ["button", "mode", "register", "poll"])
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
