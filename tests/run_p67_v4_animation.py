"""Exercise the exact P67 v4 animation context, completion and opacity ABI."""
import argparse
from pathlib import Path
import struct

from unicorn.arm_const import UC_ARM_REG_SP
from p67_v4_firmware import Firmware

CTX, OBJ, DONE, CHANNEL, ANIM = (0x20005000 + i * 0x1000 for i in range(5))


def defaults():
    values = [0] * 70
    for i in (0, 1, 2, 3, 4, 5, 9, 10, 11, 12, 28, 29):
        values[i] = 0x7FFF
    return values


def verify(ap):
    m = Firmware(ap)
    guard = b"\xA5" * 4
    m.cpu.mem_write(CTX - 4, guard * 72)
    m.call("transition_init", CTX)
    assert m.read(CTX - 4, 288) == guard + struct.pack("<70I", *defaults()) + guard
    trace = []

    def capture(*regs):
        stack = m.cpu.reg_read(UC_ARM_REG_SP)
        args = struct.unpack("<8I", m.read(stack, 32))
        trace.append((regs, args))

    # Keep both real native wrappers, including channel direction and callbacks.
    m.model(0x0C8710DC, capture)
    m.model(0x1C029344, lambda obj, flag, *_: trace.append(("clear", obj, flag)))
    m.model(0x1C066088, lambda channel, *_: trace.append(("free", channel)))
    m.model(DONE, lambda anim, *_: trace.append(("done", anim, m.word(anim))))
    m.model(m.symbols["home_style_set"], lambda *args: trace.append(args))
    m.put(ANIM, OBJ)
    m.put(ANIM + 28, CHANNEL)
    for direction, name, done, alpha, scale in (
            (1, "enter", 0x0C871AFD, (0, 255), (51, 256)),
            (2, "leave", 0x0C871B7D, (255, 0), (256, 204))):
        m.put(CTX + 8, 51 if direction == 1 else 0x7FFF)
        m.put(CTX + 36, 168, 240)
        m.put(CTX + 84, CHANNEL + 256)
        m.call("transition_" + name, OBJ, DONE | 1, CTX)
        assert trace.pop() == ((OBJ, *alpha, scale[0]),
                               (scale[1], 200, 0, DONE | 1, CTX + 36, CHANNEL + 256, direction, done))
        m.put(CHANNEL, DONE | 1, 0, 0, 2, 0)
        m.call(done, ANIM)
        assert not trace and m.word(CHANNEL + 16) == 1
        m.call(done, ANIM)
        expected = [("clear", OBJ, 1)] if direction == 1 else []
        assert trace == expected + [("done", ANIM, OBJ), ("free", CHANNEL)]
        trace.clear()
    for value in (0, 127, 255):
        m.call("transition_opacity", OBJ, value, 0)
        assert trace.pop() == (OBJ, 95, value, 0)
    print("P67 v4 AP passed 280-byte animation defaults, IN/OUT channels, final callback order and opacity")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
