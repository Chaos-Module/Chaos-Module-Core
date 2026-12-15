"""Verify the per-instance 4.103.053 settings adapter and actual stock rows."""
import argparse
from pathlib import Path
import tomllib

from unicorn.arm_const import UC_ARM_REG_SP
from p67_v4_firmware import FW, Firmware


def verify(ap):
    m = Firmware(ap)
    abi = tomllib.loads((FW / "abi/settings.toml").read_text())
    assert abi["target_id"] == FW.name and abi["schema"] == 1
    table = abi["original_vtable"]
    ctx, parent, view, row = 0x20003000, 0x20004000, 0x20005000, 0x20006000
    slot = m.symbols["settings_context"]
    m.put(view + 0x78, 0x1234)
    m.put(view + 0xA4, 0x5678)
    m.model(0x0C596910, lambda size, *_: ctx if size == 12 else 0)
    m.model(0x0C7382DC, lambda *_: 0x20008000)
    m.model(0x0CA41974, lambda key, *_: key)
    created = []

    def allocate(cls, p, *_):
        created.append((cls, p))
        return {m.symbols["settings_list_class"]: view, 0x2CDC4534: row}[cls]

    m.model(0x1C029684, allocate)
    m.model(0x1C029778, lambda *_: None)
    for leaf in (0x0C88B598, 0x0C889FB8, 0x0C5964B8, 0x0C596F00, 0x0C595D88,
                 0x0C8899D8, 0x0C596100, 0x0C5974F0, 0x0C596FA0, 0x0C596670,
                 0x0C5964A8, 0x0C738300):
        m.model(leaf, lambda *_: None)
    main = 0x200E1B50
    assert m.word(main + 20) == 0x160000
    m.call(m.word(main + 84), main, parent, 0)
    assert created == [(m.symbols["settings_list_class"], parent)]
    assert m.word(slot) == ctx and m.word(ctx) == m.word(ctx + 4) == view
    assert m.call(m.word(main + 128)) == view
    start = view + abi["live_vtable_offset"]
    assert [m.word(start + i * 4) for i in range(10)] == table
    assert m.word(start - 4) == 0x1234 and m.word(start + 40) == 0x5678
    assert m.symbols["settings_list_set_adapter"] == 0x0C88997D
    assert m.symbols["settings_list_refresh"] == 0x0C88A7C1
    assert m.call(table[1], view, 6, 0) == 6
    assert m.call(table[1], view, 0x1FD, 0) == 0xFD
    service, flags = 0x20007000, 0x20009000
    m.put(0x200EB21C, service)
    m.put(service + 4, 0x20007101)
    m.model(0x0C901054, lambda *_: flags)
    m.model(0x20007100, lambda app, *_: available if app == 15 else 0)
    counts = set()
    for available in (0, 1):
        for hidden in (0, 1):
            m.cpu.mem_write(flags + 0x120, bytes([hidden]))
            count = m.call(table[5], view, 0)
            assert count == 9 + available - hidden
            counts.add(count)
            m.call(m.word(main + 92), main, end=0x0C88A7EA)
            assert m.word(view + 0xBC) == count
    assert (min(counts), max(counts)) == (abi["min_rows"], abi["max_rows"])

    calls = []

    def record(name, n):
        def capture(*args):
            stack = m.cpu.reg_read(UC_ARM_REG_SP)
            calls.append((name, *args, *(m.word(stack + i * 4) for i in range(n))))
        m.model(m.symbols[name], capture)

    record("settings_row_config", 3)
    record("settings_row_update", 2)
    record("lv_obj_add_event_cb", 0)
    assert m.call(table[2], view, 0, 0) == row
    assert created[-1] == (0x2CDC4534, view)
    assert m.read(row + 0x62, 2) == b"\1\1"
    logs = []
    m.model(0x0CA4EF40, lambda level, _, fmt, __: logs.append((level, fmt)))
    assert m.call(table[2], view, 99, 0) == 0
    assert logs == [(3, 0x2CC88DC0)]
    m.call(table[3], view, row, 0, 0)
    icon, title, subtitle = (m.word(0x200E1BF8 + offset) for offset in (0, 4, 8))
    click = ("lv_obj_add_event_cb", row, 0x0C7544A5, 7, 0)
    assert calls == [("settings_row_config", row, icon, title, subtitle, 0, 0, 9), click,
                     ("settings_row_update", row, icon, title, subtitle, 0, 1), click], calls
    m.model(0x0C596B38, lambda ptr, *_: calls.append(("free", ptr)))
    m.call(m.word(main + 112), main)
    assert calls[-1] == ("free", ctx) and m.word(slot) == 0 and m.call(m.word(main + 128)) == 0
    print("P67 v4 settings: adapter copy, 8/9/10 rows, create/bind, refresh and teardown passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
