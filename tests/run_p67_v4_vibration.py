"""Verify the v4 FloatingDot temporary vibration action without playing a waveform."""
import argparse
from pathlib import Path

from p67_v4_firmware import Firmware
from p67_v4_rust import load_probe

PROBE = """
#[path = "@CORE@/platform/p67_display/vibration.rs"] mod vibration;
#[no_mangle]
pub unsafe extern "C" fn toggle() -> i32 { vibration::toggle_mute() }
"""


def verify(ap):
    m = Firmware(ap)
    toggle = load_probe(m, PROBE, ["toggle"])["toggle"]
    slot = m.symbols["vibration_runtime_disabled"]
    calls = []
    status = disabled = 0
    handle = 11

    def request(fd, packet, size, _):
        assert fd == 11
        assert m.read(packet + 4, 3) == bytes([15, 132, 132])
        calls.append(("query", size))
        return size

    def receive(fd, packet, size, _):
        assert fd == 11 and size == 132
        m.put(packet, status & 0xFFFFFFFF)
        m.cpu.mem_write(packet + 8, bytes([disabled]))
        return 132

    m.model(0x0C54DCD0, lambda *_: handle)
    m.model(0x0CA5CF98, request)
    m.model(0x0CA5CE20, receive)
    m.model(0x0CA2661C, lambda fd, *_: calls.append(("close", fd)))
    m.model(0x0CA4EF40, lambda *_: None)
    m.model(0x0C54E7AC, lambda *_: raise_persistent_write())
    m.put(slot, 0xAABBCC00)
    # Passing null stops immediately after the playback gate with -4.
    # With temporary mute active, the AP rejects playback earlier with -5.
    assert m.call(0x0C8FB0E8, 0) == 0xFFFFFFFC
    for _ in range(4):
        calls.clear()
        assert m.call(toggle) == 0 and not calls
        assert m.word(slot) == 0xAABBCC01 and m.call(0x0C8FB0E8, 0) == 0xFFFFFFFB
        assert m.call(toggle) == 0 and m.word(slot) == 0xAABBCC00
        assert calls == [("query", 132), ("close", 11)]
    assert m.call(toggle) == 0
    disabled = 1
    assert m.call(toggle) == 0xFFFFFFA1 and m.word(slot) == 0xAABBCC01
    status, disabled = -5, 0
    assert m.call(toggle) == 0xFFFFFFFB and m.word(slot) == 0xAABBCC01
    handle = -19
    assert m.call(toggle) == 0xFFFFFFED and m.word(slot) == 0xAABBCC01
    handle, status = 11, 0
    assert m.call(0x0C8FB718) == 0 and m.word(slot) == 0xAABBCC00
    m.put(slot, 0xAABBCC02)
    assert m.call(toggle) == 0xFFFFFFA1 and m.word(slot) == 0xAABBCC02
    print("P67 v4 passed temporary vibration mute, native refresh, preferences and service errors")


def raise_persistent_write():
    raise AssertionError("must not persist a vibration setting")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
