"""Exercise both v4 launcher accessors and the production preference adapter."""
import argparse
from pathlib import Path

from p67_v4_firmware import Firmware
from p67_v4_rust import load_probe


PROBE = """
#[path = "@CORE@/platform/p67_display/layout.rs"] mod layout;
fn data_range(p: usize, n: usize) -> bool {
    p & 3 == 0 && p >= 0x20000000 && p.checked_add(n).is_some_and(|v| v <= 0x20200000)
}
#[no_mangle]
pub unsafe extern "C" fn read() -> u32 { layout::preference() }
#[no_mangle]
pub unsafe extern "C" fn select(n: u32) -> bool { layout::select(n) }
"""


def verify(ap):
    m = Firmware(ap)
    test = load_probe(m, PROBE, ["read", "select"])
    model = 0x20003200
    slot = m.symbols["launcher_model_slot"]
    calls = []
    result = 1

    def save(path, key, ptr, size):
        assert m.read(path, 32).split(b"\0")[0] == b"/data/app/launcher/setting.db"
        assert m.read(key, 10) == b"layout_v1\0" and size == 1
        calls.append(m.read(ptr, 1)[0])
        return result

    def notify(event, arg, size, _):
        assert (event, arg, size) == (0x10000, 0, 1)
        calls.append(("refresh", m.read(model + 0x70, 1)[0]))

    m.model(0x0CA4EF40, lambda *_: None)
    m.model(0x0C914388, save)
    m.model(0x0C8F7474, notify)
    assert m.call("launcher_layout_get") == m.call("launcher_layout_set", 1) == 0
    for invalid in (0, model + 1, 0xFFFFFFFC):
        m.put(slot, invalid)
        assert m.call(test["read"]) == 0xFFFFFFFF
        assert m.call(test["select"], 0) == 0
    m.put(slot, model)
    m.put(model + 0x70, 0xAA55FF09)
    assert m.call(test["select"], 1) == 0 and not calls
    m.put(model + 0x70, 0xAA55FF00)
    for choice in (2, 1, 0):
        calls.clear()
        assert m.call(test["select"], choice) == 1
        assert m.call(test["read"]) == choice
        assert m.word(model + 0x70) == 0xAA55FF00 | choice
        assert m.call("launcher_layout_set", choice) == m.call(test["select"], choice) == 1
        assert calls == [choice, ("refresh", choice)]
    for result in (0, 2, -5):
        calls.clear()
        assert m.call(test["select"], 2) == 0
        assert m.call(test["select"], 3) == 0
        assert calls == [2] and m.call(test["read"]) == 0
    print("P67 v4 AP passed layout persistence, duplicate, notification, missing model and failure paths")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
