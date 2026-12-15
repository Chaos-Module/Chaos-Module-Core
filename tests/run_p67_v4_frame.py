"""Execute native LVGL refresh, PM, snapshot and buffer paths in the ARM model."""
import argparse
from pathlib import Path
import struct
from unicorn.arm_const import UC_ARM_REG_R11
from p67_v4_firmware import Firmware
from p67_v4_rust import load_probe

PROBE = """
#[path = "@CORE@/platform/p67_transitions"]
mod transitions {
    mod frame;
    mod memory;
    #[no_mangle]
    pub unsafe extern "C" fn run(op: u32, a: u32, b: u32) -> u32 {
        match op {
            0 => frame::frame_idle() as u32,
            1 => frame::frame_fence() as u32,
            2 => frame::top(),
            3 => frame::allocate(),
            4 => frame::capture(a, b) as u32,
            _ => { frame::release(b); 0 }
        }
    }
}
"""
DISPLAY, LAYER, NEXT, ROOT, DRAW, DATA = (0x20003000 + 0x1000*i for i in range(6))


def power(m):
    lock = m.symbols["transition_snapshot_lock"]
    assert m.read(lock, 16) == b"miwear-snapshot\0"
    m.model(0x0C9F3FD4, lambda domain, *_: 37)
    m.model(0x0C9F3FFC, lambda domain, state, *_: 0 if state == 37 else 1)
    m.model(0x0C9F3F08, lambda *_: 0)
    m.model(0x0CA61C8C, lambda p, *_: m.put(p, 1, 0, 0, 0))
    count = lock+104
    for name, n in (("stay", 1), ("stay", 2), ("relax", 1), ("relax", 0)):
        m.call("transition_pm_" + name, lock)
        assert m.word(count) == n
    return count


def verify(ap):
    m = Firmware(ap)
    run = load_probe(m, PROBE, ["run"])["run"]
    pm = power(m)
    calls = []

    def call(op, *args):
        value = m.call(run, op, *args, limit=50000)
        assert m.word(pm) == 0
        return value

    assert not call(0) and not call(1) and not call(2)
    m.put(0x20101320, DISPLAY)
    m.put(DISPLAY + 0x2C8, ROOT, ROOT + 256)
    m.put(DISPLAY + 680, LAYER)
    m.put(LAYER + 108, NEXT)
    assert call(0) == 1 and call(2) == ROOT
    # The hardware refresh sets and clears bit 2. Bit 1 on v3 is unrelated.
    m.cpu.mem_write(DISPLAY + 58, b"\x02")
    m.cpu.reg_write(UC_ARM_REG_R11, DISPLAY)
    m.call(0x2C2A4C, end=0x2C2A6E)
    assert not call(0) and not call(1)
    m.cpu.reg_write(UC_ARM_REG_R11, DISPLAY)
    m.call(0x2C2C76, end=0x2C2C86)
    assert m.read(DISPLAY+58, 1) == b"\x02" and call(0)
    for addr, value in ((LAYER+100, 1), (NEXT+100, 1), (NEXT+108, LAYER),
                        (NEXT+108, 0xFFFFFFFC), (NEXT+108, ROOT+1)):
        m.put(addr, value)
        assert not call(0) and not call(1)
        m.put(addr, 0)
    assert m.call("transition_frame_finish") == 0  # native idle queue
    assert call(1) == 1

    def finish(*_):
        assert m.word(pm) == 1
        calls.append("finish")
        if busy:
            m.put(NEXT+100, 1)
        return status

    m.model(m.symbols["transition_frame_finish"], finish)
    for busy, status in ((False, 1), (True, 0), (False, 0)):
        assert call(1) == int(not busy and not status)
        m.put(NEXT+100, 0)
    assert calls == ["finish"]*3
    m.model(0x1C066038, lambda n, *_: DRAW if n == 28 else 0)
    m.model(0x1C066088, lambda p, *_: calls.append(("free", p)))
    m.model(m.symbols["image_cache_drop"], lambda p, *_: calls.append(("drop", p)))
    # Initialize the actual draw-buffer allocator table. Only heap leaves
    # are modeled. The AP computes depth, stride, padding and alignment.
    m.call(0x1C032334)
    m.model(0x1C066018, lambda n, *_: DATA+32 if n == 336*480*3+63 else 0)
    assert call(3) == DRAW
    assert struct.unpack("<BBHHHH", m.read(DRAW, 10)) == (25, 15, 48, 336, 480, 1008)
    assert m.word(DRAW+16) == DATA+64 and m.word(DRAW+20) == DATA+32

    def snapshot(obj, color, dest, _):
        assert m.word(pm) == 1 and (obj, color, dest) == (ROOT, 15, DRAW)
        return status

    m.model(0x1C065C58, snapshot)
    for status in (1, 0, 2):
        assert call(4, ROOT, DRAW) == int(status == 1)
    call(5, 0, DRAW)
    assert calls[3:] == [("drop", DRAW), ("free", DATA+32), ("free", DRAW)]
    print("P67 v4 AP and Rust passed render flags, task chains, balanced PM, fence and draw-buffer ownership")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
