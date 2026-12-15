"""Verify the v4 home tile registry, ownership and lazy creation on the exact AP."""
import argparse
from pathlib import Path

from p67_v4_firmware import Firmware
from run_p67_v4_home import panels


def tiles(m, objects, widgets=2):
    s = m.symbols
    main = s["home_scene"]
    scene = m.word(m.word(s["home_cross_root"]) + 4)
    ctx, model, widget_list = 0x20020100, 0x20020200, 0x20020300
    m.put(main + 0x38, scene)
    m.put(main + 0x44, ctx)
    m.put(ctx, model)
    m.put(model + 0x90, 0x20004101)
    m.put(widget_list, widgets, 0x20020400)
    m.model(0x20004100, lambda *_: widget_list)
    m.model(0x0C8A3D88, lambda *_: main)
    m.model(0x0CA4EF40, lambda *_: None)
    m.model(0x0C81E9D0, lambda *_: 3)
    m.model(0x1C057160, lambda *_: None)
    m.model(0x1C02F950, lambda root, parent, *_: m.put(root + 4, parent))
    # Stop at the subscription call, after stock creation and attachment.
    m.call(0x0C6AFE84, main, scene, end=0x0C6AFEE0)
    host, pager = m.word(ctx + 0x28), m.word(ctx + 0x44)
    assert host == m.word(s["home_dial_host"]) and pager in objects[host]
    assert m.word(pager) == s["home_tiles_class"] and m.read(pager + 0x95, 1) == b"\x02"
    heap = 0x20030000

    def alloc(size, *_):
        nonlocal heap
        base = heap
        heap += (size + 7) & ~7
        return base

    def resize(base, size, *_):
        dst = alloc(size)
        m.cpu.mem_write(dst, m.read(base, size - 4))
        return dst

    m.model(0x1C066018, alloc)
    m.model(0x1C0660AC, resize)
    m.call(0x0C6AF310, pager, end=0x0C6AF3E8)
    count = m.call(0x0C899F14, pager)
    assert count == max(widgets, 1) + 2
    table = m.word(pager + 0x88)
    records = [m.word(table + 4*i) for i in range(count)]
    callbacks = [0x0C6AFDC1, *([s["home_widget_create"]] * widgets or [s["home_widget_add_create"]]),
                 s["home_control_create"]]
    assert [m.word(r) for r in records] == callbacks
    assert all(m.word(r + 0x30) == 0 for r in records)
    assert all(m.word(r + 0x28) == i for i, r in enumerate(records[1:-1], int(not widgets)))
    capacity = m.word(pager + 0xA4)
    assert capacity == (10 if widgets else 11)
    created = []

    def created_view(view, index, *_):
        assert m.read(pager + 0xAE, 1)[0] & 2
        assert m.word(view) == s["home_tile_class"] and m.word(view + 4) == pager
        record = m.word(view + 0x34)
        assert m.word(record + 0x30) == view and m.word(record + 0x28) == index
        created.append(record)

    for cb in set(callbacks):
        m.model(cb, created_view)
    m.call(0x0C894CF0, pager, end=0x0C894DCA)
    assert created == records[:min(capacity, count)-1] + records[-1:]
    assert not m.read(pager + 0xAE, 1)[0] & 2
    views = [m.word(r + 0x30) for r in records]
    assert [v for v in views if v] == objects[pager]
    return ctx, pager, records, views


def windows(m, objects, pager, views):
    s = m.symbols
    notice_record = s["home_panel_table"] + 60
    notice, control = 0x20028000, 0x20028100
    m.model(0x1C066060, lambda size, *_: {68: notice, 60: control}[size])
    m.model(0x0C645770, lambda *_: 0x20029000)
    for leaf in (0x002C6C88, 0x002C5D14, 0x002C5680, 0x002C569C, 0x002C5648, 0x002C5664,
                 0x002C56B8, 0x002C56D4):
        m.model(leaf, lambda *_: None)
    content = m.word(notice_record + 12)
    m.call(0x0C6F423C, content, end=0x0C6F42B8)
    assert m.word(s["home_notice_context"]) == notice and m.word(notice + 12) == m.word(notice_record)
    m.call(0x0C646A28, views[-1], end=0x0C646AD8)
    assert m.word(s["home_control_context"]) == control and m.word(control + 56) == pager
    for parent, win in ((views[-1], m.word(control + 4)), (content, m.word(notice + 8))):
        assert m.word(win) == s["home_box_class"] and objects[parent] == [win]
    return control, notice


def verify(ap):
    for widgets in (0, 1, 2, 5, 12):
        m = Firmware(ap)
        objects = panels(m)
        ctx, pager, records, views = tiles(m, objects, widgets)
        windows(m, objects, pager, views)
    print("P67 v4 AP passed stock home tile registration, lazy views, control and notification ownership")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
