"""Exercise the production About adapter and shared label fitter against P67 v4."""
import argparse
from pathlib import Path

from p67_v4_firmware import Firmware
from p67_v4_rust import load_probe
from run_p67_v4_about import About


PROBE = '''
#[path = "@CORE@/app.rs"] mod app;
#[path = "@CORE@/io.rs"] mod io;
#[path = "@CORE@/components.rs"] mod components;
#[path = "@CORE@/ui.rs"] mod ui;
#[path = "@CORE@/platform/about.rs"] mod about;
mod core_pages {
    use core::ffi::c_void;
    pub const SETTINGS_ID: u16 = 1;
    pub const ABOUT_ID: u16 = 2;
    pub const TOOLS_ID: u16 = 3;
    pub extern "C" fn on_create(_: *mut c_void, _: *mut c_void, _: *mut c_void) -> i32 { unreachable!() }
    pub extern "C" fn on_resume(_: *mut c_void) -> i32 { unreachable!() }
    pub use on_resume as on_pause;
    pub use on_resume as on_destroy;
}
mod homepage {
    pub unsafe fn mount(_: *mut core::ffi::c_void) { unreachable!() }
    pub unsafe fn resume() { unreachable!() }
    pub use resume as pause;
    pub use resume as unmount;
}
#[no_mangle]
pub unsafe extern "C" fn set(owner: u32, field: u32, ptr: *const u8, len: usize) -> i32 {
    about::set(owner, field, core::slice::from_raw_parts(ptr, len))
}
#[no_mangle]
pub unsafe extern "C" fn remove(owner: u32) { about::remove(owner); }
'''


def verify(ap):
    m = Firmware(ap)
    ui = About(m)
    entries = load_probe(m, PROBE, ["set", "remove"], shared_ui=True)
    create, signal = ui.page + 84, ui.page + 60
    scratch = 0x20008000
    changes, cleared = [], []

    def label(p, s, *_):
        text = ui.string(s)
        changes.append((p, text))
        ui.text[p] = text

    m.model(m.symbols["lvx_label_set_text"], label)
    m.model(m.symbols["lvx_object_set_size"], lambda p, w, h, _: ui.sizes.update({p: (w, h)}))
    m.model(m.symbols["lv_obj_clear_flag"], lambda p, mask, *_: cleared.append((p, mask)))

    def setting(field, data, rc=0, owner=9):
        m.cpu.mem_write(scratch, data)
        actual = m.call(entries["set"], owner, field, scratch, len(data))
        assert actual == rc & 0xFFFFFFFF, (actual, rc)

    for bad in (b"\xff", b"abc\0", b"\x7f", b"x"*64, b"\xc2\x9f"):
        setting(0, bad, -22)
    setting(4, b"model", -22)
    m.put(ui.page + 20, 0x160018)
    setting(0, b"name", -19)
    m.put(ui.page + 20, 0x160025)
    m.put(signal, 0x20009001)
    setting(0, b"name", -16)
    assert m.word(create) == ui.create
    m.put(signal, ui.signal)
    values = ("表"*21, "型号", "系统", "4.103.053")
    for i, value in enumerate(values):
        setting(i, value.encode())
    setting(0, b"other", -16, owner=10)
    new_create, new_signal = m.word(create), m.word(signal)
    assert new_create != ui.create and new_signal != ui.signal
    m.call(entries["remove"], 10)
    assert (m.word(create), m.word(signal)) == (new_create, new_signal)

    ui.available = False
    m.call(new_create, ui.page, ui.ROOT, 0)
    assert not changes and not ui.aligns
    ui.available = True

    def check(name, lines):
        assert ui.aligns == ui.flow() * 2
        assert ui.sizes[ui.obj(12)] == (304, lines * 42 + 8)
        assert len(changes) == len(cleared) == 4
        for offset, text, (obj, shown), (target, mask) in zip(
                ui.FIELDS, (name, *values[1:]), changes, cleared, strict=True):
            assert ui.obj(offset) == obj == target and mask == 16
            assert shown.replace("\n", "") == text and ui.text[obj] == shown
        assert ui.text[ui.obj(0x1C)] == "mac" and ui.text[ui.obj(0x34)] == "serial"
        assert ui.events[-1] == (ui.obj(0x24), 0x0C73A4C9, 4, 0)
        changes.clear()
        cleared.clear()
        ui.aligns.clear()

    m.call(new_create, ui.page, ui.ROOT, 0, limit=80000)
    check(values[0], 3)
    m.call(new_signal, ui.page, 0x11, 0, 0)
    assert not changes
    m.call(new_signal, ui.page, 0x12, 0, 0, limit=80000)
    check(values[0], 3)
    setting(0, b"Short")
    m.call(new_signal, ui.page, 0x12, 0, 0, limit=80000)
    check("Short", 1)
    m.call(ui.destroy, ui.page)
    m.put(ui.page+56, 0)
    m.call(new_signal, ui.page, 0x12, 0, 0)
    assert not changes and not ui.aligns
    m.call(entries["remove"], 9)
    assert (m.word(create), m.word(signal)) == (ui.create, ui.signal)
    for slot, stock, other, other_stock in ((signal, ui.signal, create, ui.create),
                                            (create, ui.create, signal, ui.signal)):
        setting(0, b"again")
        m.put(slot, 0x20009001)
        setting(1, b"busy", -16)
        m.call(entries["remove"], 9)
        assert m.word(slot) == 0x20009001 and m.word(other) == other_stock
        m.put(slot, stock)
    print("P67 v4 Rust About adapter passed 63-byte wrapping, native flow, locale, owner and restoration")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
