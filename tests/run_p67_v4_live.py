"""Submit real v4 LVGL image tasks from the Core live launcher listener."""
import argparse
from pathlib import Path
import struct

from p67_v4_firmware import Firmware
from p67_v4_rust import load_probe
from run_p67_v4_draw import EVENT, LAYER, TEXTURE, SCREEN, image_queue
from run_p67_v4_grid import GRID
from run_p67_v4_grid_adapter import FRAME, PROBE
from run_p67_v4_home import panels
from run_p67_v4_home_adapter import link_tree
from run_p67_v4_tiles import tiles

LIVE = """
#[no_mangle]
pub unsafe extern "C" fn live(op: u32, root: u32, owner: u32, texture: u32) -> u32 {
    use display::grid::live;
    let i = (op >> 8) as usize;
    match op & 255 {
        0 => live::bind(i, root, owner, texture) as u32,
        1 => live::sampling(i, root) as u32,
        2 => { live::present(i, root, texture); 0 },
        _ => { live::detach(i, root, op & 255 == 4); 0 }
    }
}
"""


def verify(ap):
    m = Firmware(ap)
    s = m.symbols
    entry = load_probe(m, PROBE + LIVE, ["live"], platform_extra=FRAME)["live"]
    scroll = set()
    objects = panels(m, scroll=scroll)
    ctx, pager, _, _ = tiles(m, objects)
    main = s["home_scene"]
    m.model(s["page_current"], lambda *_: main)
    m.cpu.mem_write(main + 45, b"\x11")
    m.cpu.mem_write(ctx + 6, b"\x01")
    root = m.call(0x0C6B54F8)
    page = m.word(root + 4)
    m.put(s["launcher_root_slot"], root)
    m.put(s["launcher_grid_slot"], GRID)
    m.put(GRID, s["launcher_grid_class"], root)
    m.put(GRID + 0x8C0, 1)
    objects[root] = [GRID]
    link_tree(m, objects)
    queue = image_queue(m)
    events, removed, invalidated = [], [], []

    def subscribe(*args):
        events.append(args)
        return 0x20061000

    def operation(op, owner=7, texture=TEXTURE):
        return m.call(entry, op, root, owner, texture, limit=50000)

    def rect(addr, bounds):
        m.cpu.mem_write(addr, struct.pack("<4i", *bounds))

    m.model(s["lv_obj_add_event_cb"], subscribe)
    m.model(s["obj_remove_event_callback"], lambda obj, cb, *_: removed.append((obj, cb)))
    m.model(s["surface_invalidate"], lambda obj, *_: invalidated.append(obj))
    assert not operation(0, texture=0)
    assert operation(0) == operation(0) == 1
    assert not operation(0, owner=9) and invalidated == [root]
    [(target, callback, code, data)] = events
    assert (target, code, data) == (root, 28, 0)
    m.put(EVENT, root, root, 28, 0, LAYER)
    clip = (2, 10, 300, 465)
    rect(LAYER + 24, clip)
    rect(page + 28, (6, 25, 317, 452))
    rect(root + 28, (0, 138, 335, 617))
    assert not operation(1)
    scroll.add(page)
    assert operation(1)
    for addr, bad in ((GRID + 0x8C0, 0x10001), (GRID + 4, 0), (root + 44, 1),
                      (root + 32, 0), (root + 32, 480), (s["launcher_grid_slot"], 0)):
        old = m.word(addr)
        m.put(addr, bad)
        assert not operation(1)
        m.put(addr, old)

    def draw():
        m.call(callback, EVENT, limit=50000)
        assert struct.unpack("<4i", m.read(LAYER + 24, 16)) == clip

    for addr, bad in ((EVENT, page), (EVENT + 4, page), (EVENT + 8, 25),
                      (EVENT + 16, 0xFFFFFFFC), (root + 4, 0), (root + 32, 453)):
        old = m.word(addr)
        m.put(addr, bad)
        draw()
        assert not queue
        m.put(addr, old)
    draw()
    assert queue.pop() == (TEXTURE, (6, 138, 300, 452))
    operation(2, texture=TEXTURE + 64)
    rect(root + 28, (-20, -40, 315, 439))
    draw()
    assert queue.pop() == (TEXTURE + 64, (6, 25, 300, 439))
    rect(LAYER + 24, SCREEN)
    clip = SCREEN
    rect(page + 28, (-12, -20, 380, 520))
    rect(root + 28, (0, 479, 335, 958))
    draw()
    assert queue.pop() == (TEXTURE + 64, (0, 479, 335, 479))
    operation(3)
    draw()
    assert not queue and removed == [(root, callback)]
    assert invalidated == [root] * 3
    assert operation(0)
    operation(4)
    draw()
    assert not queue and len(removed) == 1 and len(invalidated) == 4
    assert len(events) == 2 and events[0] == events[1]
    # The non-launcher bindings must also work with the grid torn down.
    m.put(s["launcher_grid_slot"], 0)
    m.put(root + 44, 0)
    for index, x, y, expected in (
        (1, -168, 0, (0, 0, 167, 479)),
        (2, 168, 0, (168, 0, 335, 479)),
        (3, 0, -240, (0, 0, 335, 239)),
        (4, 0, 240, (0, 240, 335, 479)),
    ):
        rect(root + 28, (x, y, x + 335, y + 479))
        assert operation(index << 8) and operation((index << 8) | 1)
        draw()
        assert queue.pop() == (TEXTURE, expected)
        operation((index << 8) | 3)
        draw()
        assert not queue
    print("P67 v4 live launcher passed stock scroll, screen clipping, texture swap and delete-safe detach")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
