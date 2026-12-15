"""Test P67 v4 display and storage primitives with the exact AP in Unicorn."""
import argparse
from pathlib import Path

from unicorn import UC_HOOK_MEM_WRITE
from unicorn.arm_const import UC_ARM_REG_R1, UC_ARM_REG_SP
from p67_v4_firmware import Firmware


def screen(m):
    m.model(0x0CA4EF40, lambda *_: None)
    posted = []
    m.model(0x0C27EA2C, lambda task, *_: posted.append(task))
    for old, new, label in ((0, 1, b"AOD"), (1, 2, b"ON"), (2, 0, b"OFF")):
        m.cpu.mem_write(0x20117810 + 0x778, b"\0")
        assert m.read(m.word(0x2CE00A14 + new * 4), len(label) + 1) == label + b"\0"
        m.call(0x0C8D6D14, old, new, 0)
        assert m.call(0x0C8D9FA8) == m.read(m.symbols["power_state"], 1)[0] == new
        m.call(0x0C8D6D14, new, new, 0)
    assert posted == [0x20117F90] * 3
    for visible in (1, 1, 0, 0, 1, 0):
        m.call(0x0C82D0C8 if visible else 0x0C82D034)
        assert m.call(m.word(0x2CDED954)) == m.read(m.symbols["dial_visible"], 1)[0] == visible


def tree(m):
    display, layer, parent, attrs, items = 0x20003000, 0x20003400, 0x20003500, 0x20003600, 0x20003700
    m.put(0x20101320, display)
    m.put(display + 0x2CC, layer)
    assert m.call("system_layer", display) == m.call("system_layer", 0) == layer
    assert m.call("child_count", parent) == m.call("child_at", parent, 0) == 0
    objects = [0x20004000 + i * 256 for i in range(4)]
    for obj in objects:
        m.put(obj + 4, parent)
    m.put(parent + 8, attrs)
    m.put(attrs, items)
    m.put(attrs + 0x30, 0xDEAD, 4)
    m.put(items, *objects)
    assert m.call("child_count", parent) == 4
    assert [m.call("child_at", parent, i) for i in range(-5, 5)] == [0, *objects, *objects, 0]
    calls = []
    m.model(0x1C081EC8, lambda p, code, arg, _: calls.append((p, code, arg)))
    m.model(m.symbols["surface_invalidate"], lambda p, *_: calls.append(p))
    for source, dest in ((3, 0), (0, -1), (2, 1), (1, 1), (0, 4), (0, -5)):
        calls.clear()
        m.call("child_move", objects[source], dest)
        if -4 <= dest < 4 and source != dest % 4:
            objects.insert(dest % 4, objects.pop(source))
            assert calls == [(parent, 40, 0), parent]
        else:
            assert not calls
        assert [m.call("child_at", parent, i) for i in range(4)] == objects


def images(m):
    img, display = 0x20005000, 0x20003000
    extents = []
    m.put(img, m.symbols["home_img_class"])
    m.model(0x1C02FBEC, lambda p, *_: display if p == img else 0)
    m.model(0x1C031210, lambda *_: 0)  # display refresh disabled
    m.model(0x1C02A588, lambda p, *_: extents.append(p))
    m.call("image_scale", img, 175, 300)
    m.call("image_pivot", img, 12, -4)
    assert [m.word(img+i) for i in range(0x50, 0x60, 4)] == [175, 300, 12, 0xFFFFFFFC]
    m.call("image_pivot", img, 12, -4)
    assert extents == [img, img]
    m.call("image_set_zoom", img, 256)
    m.call("image_pivot", img, 0, 0)
    assert [m.word(img+i) for i in range(0x50, 0x60, 4)] == [256, 256, 0, 0]
    assert extents == [img] * 4


def seek(m):
    file, inode, methods, err, driver = 0x20006000, 0x20006100, 0x20006200, 0x20006300, 0x20006400
    releases = []

    def lookup(fd, out, flags, _):
        assert flags == 0
        if fd != 7:
            return -9
        m.put(out, file)
        return 0

    def driver_seek(f, _, lo, hi):
        assert f == file and (hi, lo) == (0, 0) and m.word(m.cpu.reg_read(UC_ARM_REG_SP)) == 2
        m.put(file + 8, 456, 2)
        m.cpu.reg_write(UC_ARM_REG_R1, 2)
        return 456

    def position(fd, offset, mode):
        # The 64-bit offset must skip R1. The origin is the fifth argument word.
        lo = m.call("capture_lseek", fd, 0x12345678, offset & 0xFFFFFFFF, offset >> 32, mode)
        return m.cpu.reg_read(UC_ARM_REG_R1) << 32 | lo

    m.model(0x0CA0F2E0, lookup)
    m.model(0x0CA0F3B8, lambda ptr, *_: releases.append(ptr))
    m.model(0x0CA40254, lambda *_: err)
    m.model(driver, driver_seek)
    assert position(7, 0xFFFFFFFC, 0) == 0xFFFFFFFC
    assert position(7, 7, 1) == 0x100000003
    assert position(7, -1, 0) == 2**64-1 and m.word(err) == 22
    assert position(7, 0, 2) == 2**64-1 and m.word(err) == 38
    assert position(8, 0, 0) == 2**64-1 and m.word(err) == 9
    m.put(file + 16, inode)
    m.put(inode + 20, methods)
    m.put(methods + 16, driver | 1)
    assert position(7, 0, 2) == 0x2000001C8
    assert releases == [file]*5


def cache(m):
    # RAM-backed register model, never device IO.
    writes = []
    m.cpu.mem_map(0x07FFA000, 0x3000)
    m.cpu.hook_add(UC_HOOK_MEM_WRITE, lambda _, __, p, size, v, ___: writes.append((p, size, v)),
                   begin=0x07FFA000, end=0x07FFCFFF)
    for bank, base in ((0, 0x07FFA000), (1, 0x07FFC000)):
        writes.clear()
        assert m.call("home_cache_clean", bank, 0x20000013, 66) == 0
        assert writes == [(base + 0x80, 4, addr) for addr in (0x20000000, 0x20000020, 0x20000040)]
        writes.clear()
        assert m.call("home_cache_clean", bank, 0x20000000, 0x1FE1) == 0
        assert writes == [(base + 0x34, 4, 1)]


def verify(ap):
    m = Firmware(ap)
    for percent in (0, 19, 20, 77, 100, 101, 0xFFFFFFFF):
        m.put(0x20116D00 + 0x84, 0xDEADBEEF, percent, 0xBADCAFE)
        assert m.call("battery_level") == percent
    screen(m)
    tree(m)
    images(m)
    seek(m)
    cache(m)
    print("P67 v4 AP passed screen, dial, battery, system layer, child order, image geometry, 64-bit seek and cache ranges")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
