"""Run the production animation adapter against both firmware IN/OUT readers."""
import argparse
from pathlib import Path
import struct

from unicorn.arm_const import UC_ARM_REG_SP
from p67_v4_firmware import Firmware
from p67_v4_rust import load_probe
from run_p67_v4_animation import CTX, OBJ, DONE, defaults

PROBE = """
#[path = "@CORE@/platform/p67_transitions"]
mod transitions {
    mod memory;
    mod recipe;
    #[no_mangle]
    pub unsafe extern "C" fn check(arg: u32, input: u32, output: u32, dst: *mut u32) -> u32 {
        let Some(scalars) = recipe::request(arg, input, output) else { return 0 };
        let native = recipe::expand(&scalars);
        dst.cast::<recipe::Context>().write(native);
        dst.add(recipe::WORDS).cast::<recipe::Arguments>().write(recipe::arguments(false, dst as u32));
        dst.add(recipe::WORDS + recipe::ARGS).cast::<recipe::Arguments>().write(recipe::arguments(true, 0));
        1
    }
    #[no_mangle]
    pub unsafe extern "C" fn animate(object: u32, done: u32, input: u32, closing: u32) {
        let open = recipe::request(0, input, 0).unwrap();
        let values = if closing != 0 { recipe::exit(open) } else { open };
        recipe::animate(object, done, closing != 0, &values);
        recipe::opacity(object, 129);
    }
}
"""
INPUT, OUTPUT, DEST = 0x20004000, 0x2000400C, 0x2000A000


def verify(ap):
    m = Firmware(ap)
    e = load_probe(m, PROBE, ["check", "animate"])
    enter, leave = (m.symbols["transition_" + k] for k in ("enter", "leave"))
    encoded = defaults()
    encoded[2] = 51
    encoded[9:13] = 168, 240, 200, 0
    guard = b"\xCE" * 4

    def check(arg=0, entry=INPUT, out=OUTPUT, ok=True):
        m.cpu.mem_write(DEST - 4, guard * 78)
        assert m.call(e["check"], arg, entry, out, DEST) == int(ok)
        if ok:
            expected = struct.pack("<76I", *encoded, enter, DEST, 0, leave, 0, 0)
            assert m.read(DEST - 4, 312) == guard + expected + guard
        else:
            assert m.read(DEST - 4, 312) == guard * 78

    check(entry=0, out=0)
    check()
    m.put(INPUT, enter, CTX, 0, leave, 0, 0)
    # Only scalars from the caller may survive. Include stale pointers at both
    # the old list offset and the v4 list offset, plus nondefault timing.
    m.cpu.mem_write(CTX, b"\xA5" * 280)
    m.put(CTX, 2, 239, 44, 230)
    m.put(CTX + 36, 102, 185, 450, 37)
    encoded[:4] = (2, 239, 44, 230)
    encoded[9:11] = 102, 185
    check()
    for address, value in ((INPUT, 0), (INPUT, leave), (INPUT + 4, CTX + 1),
                           (INPUT + 4, 0x20160000 - 276), (INPUT + 4, 0xFFFFFFFC),
                           (INPUT + 8, 1), (OUTPUT, enter), (OUTPUT + 4, CTX),
                           (OUTPUT + 8, 1)):
        previous = m.word(address)
        m.put(address, value)
        check(ok=False)
        m.put(address, previous)
    for arg, entry, out in ((7, INPUT, OUTPUT), (0, INPUT+1, OUTPUT), (0, INPUT, OUTPUT+1),
                            (0, 0x20160000 - 8, 0), (0, 0, 0xFFFFFFFC)):
        check(arg, entry, out, ok=False)
    trace = []

    def capture(*regs):
        stack = m.cpu.reg_read(UC_ARM_REG_SP)
        args = struct.unpack("<8I", m.read(stack, 32))
        pivot = struct.unpack("<2I", m.read(args[4], 8))
        trace.append((regs, *args[:4], pivot, *args[5:7]))

    m.model(0x0C8710DC, capture)
    m.model(m.symbols["home_style_set"], lambda *args: trace.append(args))
    for closing in (0, 1):
        m.call(e["animate"], OBJ, DONE | 1, INPUT, closing)
    assert trace == [((OBJ, 2, 239, 44), 230, 200, 0, DONE | 1, (102, 185), 0, 1),
                     (OBJ, 95, 129, 0),
                     ((OBJ, 255, 0, 256), 204, 200, 0, DONE | 1, (102, 185), 0, 2),
                     (OBJ, 95, 129, 0)]
    print("P67 v4 Rust passed owned animation scalars, launch bounds, custom-data exclusion and AP playback")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
