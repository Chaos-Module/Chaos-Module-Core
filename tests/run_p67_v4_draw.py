"""Verify v4 LVGL image task geometry, copied source and layer damage area."""
import argparse
from pathlib import Path
import struct
from p67_v4_firmware import Firmware

EVENT, LAYER, DESC, TEXTURE, AREA, TASK = (0x20009000 + i * 0x1000 for i in range(6))
SCREEN = (0, 0, 335, 479)


def image_queue(m):
    done = []

    def info(source, header, *_):
        assert source in (TEXTURE, TEXTURE + 64)
        m.put(header, 0x0F19, 480 << 16 | 336, 1008)
        return 1

    def allocate(size, *_):
        assert size == 120 + 112
        m.cpu.mem_write(TASK, bytes(size))
        return TASK

    def submit(layer, task, *_):
        assert layer == LAYER and task == TASK and m.word(layer + 100) == TASK
        assert m.read(task + 4, 1) == b"\x05" and m.word(task + 112) == TASK + 120
        assert struct.unpack("<4i", m.read(task + 8, 16)) == SCREEN
        assert struct.unpack("<4i", m.read(task + 24, 16)) == SCREEN
        clip = struct.unpack("<4i", m.read(task + 56, 16))
        done.append((m.word(task + 120 + 28), clip))
        m.put(layer + 100, 0)

    # Keep the actual AP descriptor init, bounds transform, task creation and
    # copying. Only the image decoder, task heap and GPU dispatch are modeled.
    m.model(0x1C0370B4, info)
    m.model(0x1C0355B0, allocate)
    m.model(0x1C031AD4, submit)
    return done


def verify(ap):
    m = Firmware(ap)
    done = image_queue(m)
    m.put(EVENT, 0, 0, 28, 0, LAYER)
    assert m.call(0x002C6DA8, EVENT) == LAYER
    guard = b"\xA5" * 4
    m.cpu.mem_write(DESC - 4, guard * 30)
    m.call("surface_image_init", DESC)
    assert m.read(DESC - 4, 4) == m.read(DESC + 112, 4) == guard
    assert m.word(DESC + 20) == 112 and m.word(DESC + 28) == 0
    assert (m.word(DESC + 48), m.word(DESC + 52), m.read(DESC + 76, 1)) == (256, 256, b"\xff")
    clip = (25, 54, 233, 410)
    m.put(LAYER + 24, *clip)
    m.put(DESC + 28, TEXTURE)
    m.put(AREA, *SCREEN)
    m.call("surface_draw_image", LAYER, DESC, AREA)
    assert done == [(TEXTURE, clip)]
    m.put(DESC + 28, 0)
    m.put(LAYER + 24, *SCREEN)
    assert m.word(TASK + 120 + 28) == TEXTURE
    assert struct.unpack("<4i", m.read(TASK + 56, 16)) == clip
    print("P67 v4 AP passed LVGL image descriptor, task allocation, transformed area and clip ownership")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
