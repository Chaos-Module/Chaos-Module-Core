"""Run the stock v4 watchface borrow, draw and return around the Rust downsampler."""
import argparse
from pathlib import Path

from p67_v4_firmware import Firmware
from p67_v4_rust import load_probe


PROBE = """
use core::mem;
use generated_symbols::SYMBOLS;
#[path = "@CORE@/platform/p67_display/thumbnail.rs"] mod thumbnail;
fn data_range(p: usize, n: usize) -> bool {
    p & 3 == 0 && p >= 0x20000000 && p.checked_add(n).is_some_and(|v| v <= 0x20200000)
}
#[no_mangle]
pub unsafe extern "C" fn sample(out: *mut [u32; 84*120]) -> bool { thumbnail::thumbnail(&mut *out) }
"""


def verify(ap):
    m = Firmware(ap)
    sample = load_probe(m, PROBE, ["sample"])["sample"]
    obj, out, data = 0x20004000, 0x20005000, 0x20010000
    pool = m.symbols["dial_snapshot_pool"]
    calls, scales, locks = [], [], []
    status = 1

    def render(root, fmt, buf, _):
        assert (root, fmt) == (obj, 15)
        assert locks[-1] == ("lock", 0x200EB070)
        calls.append(buf)
        return status

    m.model(0x0C9F3454, lambda p, *_: locks.append(("lock", p)))
    m.model(0x0C9F2CE4, lambda p, *_: locks.append(("unlock", p)))
    m.model(0x1C065C58, render)
    m.model(0x1C02CDB4, lambda *_: None)
    m.model(0x1C02B21C, lambda *_: 336)
    m.model(0x1C02B230, lambda *_: 480)
    for addr in (0x002C5610, 0x002C562C, 0x002C55BC, 0x002C55D8):
        m.model(addr, lambda p, scale, selector, _: scales.append((p, scale, selector)))
    m.model(0x0CA4EF40, lambda *_: None)
    assert m.call(sample, out) == 0 and not calls
    descriptors = [0x20003000 + i * 128 for i in range(3)]
    for i, desc in enumerate(descriptors):
        m.put(pool + i*80, desc)
        m.put(desc, 0x0F19, 480 << 16 | 336, 1008, 483840, data)
    assert m.call(sample, out) == 0 and not calls  # no watchface object
    m.put(0x2011583C, obj)
    m.cpu.mem_write(data, bytes((10, 20, 30)) * (336 * 480))
    m.cpu.mem_write(data, bytes((26, 52, 78)))
    for i, desc in enumerate(descriptors):
        for j in range(3):
            m.put(pool + j*80 + 76, 0xCAFE0002 | int(j != i))
        before = m.read(pool, 3*80)
        scales.clear()
        assert m.call(sample, out, limit=9000000) == 1
        assert scales == [(obj, v, 0) for v in (168, 240, 256, 256)]
        assert calls[-1] == desc and m.read(pool, 3*80) == before
        assert locks[-1] == ("unlock", 0x200EB070)
        assert m.word(out) == 0xFF21160B and m.word(out+84*120*4-4) == 0xFF1E140A
        status = 0
        assert m.call(sample, out) == 0 and m.read(pool, 3*80) == before
        status = 1
        m.put(desc, 0x1019)
        assert m.call(sample, out) == 0 and m.read(pool, 3*80) == before
        m.put(desc, 0x0F19)
    m.put(pool + 2*80 + 76, 3)
    before = m.read(pool, 3*80)
    assert m.call(sample, out) == 0 and len(calls) == 9
    assert m.call("dial_snapshot_return", 0) == m.call("dial_snapshot_return", out) == 0
    assert m.read(pool, 3*80) == before and len(locks) == 18
    print("P67 v4 AP passed full-size watchface sampling, busy pool, bad format, draw failure and return")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
