"""Run compiled Chaos row callbacks together with the native P67 v4 list adapter."""
import argparse
from pathlib import Path
import tomllib

from unicorn.arm_const import UC_ARM_REG_SP
from p67_v4_firmware import FW, Firmware
from p67_v4_rust import load_probe

PROBE = '''
#[path = "@CORE@/settings_entry.rs"]
mod settings_entry;
mod metrics {
    pub unsafe fn fs_write_file(_: *const u8, _: &[u8]) -> bool { unreachable!() }
    pub unsafe fn chaos_fs_read(_: *const u8, _: *mut u8, _: u32) -> i32 { unreachable!() }
}
mod app {
    pub fn registered() -> bool { true }
    pub fn app_id() -> u16 { 0xcd }
}
#[no_mangle]
pub unsafe extern "C" fn install() -> i32 { settings_entry::install() }
#[no_mangle]
pub extern "C" fn retry(rc: i32) -> bool { settings_entry::retry_after(rc) }
'''


def verify(ap):
    m = Firmware(ap)
    test = load_probe(m, PROBE, ["install", "retry"])
    abi = tomllib.loads((FW / "abi/settings.toml").read_text())
    table = abi["original_vtable"]
    ctx, view, row, event = 0x20003000, 0x20004000, 0x20005000, 0x20006000
    slot, cls = m.symbols["settings_context"], m.symbols["settings_list_class"]
    start = view + abi["live_vtable_offset"]
    trace = []
    m.model(m.symbols["settings_list_refresh"], lambda target, *_: trace.append(("refresh", target)))
    available, flags, registry = 1, 0x20008000, 0x20009000
    m.put(0x200EB21C, registry)
    m.put(registry + 4, 0x20009101)
    m.model(0x0C901054, lambda *_: flags)
    m.model(0x20009100, lambda app, *_: available if app == 15 else 0)

    def check(rc):
        actual = m.call(test["install"])
        assert actual == rc & 0xFFFFFFFF, (actual, rc)
        assert m.call(test["retry"], rc) == (rc in (0, -303, -304))

    check(-304)
    for p in (0xFFFFFFFF, 0x0C0C1000, 0x20003102, 0x3DFFFFFC, 0x1C010000):
        m.put(slot, p)
        check(-301)
    m.put(slot, ctx)
    m.put(ctx, view, view + 8)
    check(-303)
    m.put(ctx + 4, view)
    check(-301)
    m.put(view, cls)
    for i in range(len(table)):
        foreign = table.copy()
        foreign[i] ^= 2
        m.put(start, *foreign)
        check(-301)
        assert [m.word(start + i * 4) for i in range(10)] == foreign
    assert trace == []

    for available in (0, 1):
        for hidden in (0, 1):
            trace.clear()
            m.put(slot, ctx)
            m.put(start, *table)
            m.cpu.mem_write(flags + 0x120, bytes([hidden]))
            check(0)
            check(0)
            assert trace == [("refresh", view)]
            adapted = [m.word(start + i * 4) for i in range(10)]
            assert [i for i in range(10) if adapted[i] != table[i]] == [1, 2, 3, 5]
            n = 9 + available - hidden
            assert m.call(adapted[5], view, 0) == n + 1
            assert m.call(adapted[1], view, n - 1, 0) == n - 1
            assert m.call(adapted[1], view, n, 0) == 0xFD
            assert m.call(adapted[1], view, n + 1, 0) == 0xFF
            assert m.call(adapted[2], view, n + 1, 0) == 0
            m.put(slot, 0)
            check(-304)

    m.put(slot, ctx)
    trace.clear()

    def inspect_row(tag):
        def check_row(p, icon, text, second):
            assert p == row and second == 0 and m.read(text, 6) == b"Chaos\0"
            path = b"/data/chaos/assets/test/settings_chaos_icon.bin\0"
            assert m.read(icon, len(path)) == path
            sp = m.cpu.reg_read(UC_ARM_REG_SP)
            trace.append((tag, *(m.word(sp + 4 * i) for i in range(3 if tag == "create" else 2))))
        return check_row

    m.model(m.symbols["settings_row_config"], inspect_row("create"))
    m.model(m.symbols["settings_row_update"], inspect_row("bind"))
    m.model(0x1C029684, lambda kind, parent, *_: row if (kind, parent) == (0x2CDC4534, view) else 0)
    m.model(0x1C029778, lambda *_: None)
    m.model(0x0C596100, lambda *_: 0)
    m.model(m.symbols["lv_obj_add_event_cb"], lambda *args: trace.append(("subscribe", *args)) or 0x20004080)
    m.model(m.symbols["settings_row_layout"], lambda ptr, *_: trace.append(("layout", ptr)))
    m.model(m.symbols["lv_obj_clear_flag"], lambda p, flag, *_: trace.append(("clear", p, flag)))
    m.model(0x002C3A60, lambda *_: 0)
    m.model(0x002C4898, lambda *args: trace.append(("height", *args)))
    m.model(m.symbols["activity_page_goto"], lambda *args: trace.append(("open", *args)))
    m.put(row + 32, 40, 100, 103)
    assert m.call(adapted[2], view, n, 0) == row
    assert m.read(row + 0x62, 2) == b"\x01\x01"
    click = trace[1][2]
    assert click & 1 and trace == [("create", 0, 0, 9), ("subscribe", row, click, 7, 0),
                                    ("clear", row, 16), ("layout", row), ("height", row, 2, 64, 0)], trace
    m.call(adapted[3], view, row, n, 0)
    assert trace[-1] == ("bind", 0, 1)
    trace.clear()
    for code in (1, 4, 8, 14, 39, 7):
        m.put(event, row, row, code)
        m.call(click, event)
    assert trace == [("open", 0xCD0000, 0, 0, 0)]
    print("P67 v4 Rust settings adapter passed rejection, rebuild, row lifecycle and click routing")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
