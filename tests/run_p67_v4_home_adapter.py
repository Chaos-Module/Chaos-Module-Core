"""Exercise the production home adapter against the stock v4 native view tree."""
import argparse
from pathlib import Path

from p67_v4_firmware import Firmware
from p67_v4_rust import load_probe
from run_p67_v4_home import panels
from run_p67_v4_tiles import tiles, windows


PROBE = """
#[path = "@CORE@/platform/p67_display"]
mod display {
    #[allow(unused_imports)]
    pub mod home;
    pub mod layout;
    mod grid {
        pub fn content_end() -> Option<i32> { unreachable!() }
        pub fn mode(_: u32) -> u32 { unreachable!() }
        pub fn style_button(_: u32) -> u32 { unreachable!() }
    }
    fn launcher_root() -> *mut core::ffi::c_void { unreachable!() }
    fn resource_range(_: u32, _: usize) -> bool { unreachable!() }
    fn data_range(p: usize, n: usize) -> bool {
        p & 3 == 0 && p >= 0x20000000 && p.checked_add(n).is_some_and(|v| v <= 0x20200000)
    }
}
#[no_mangle]
pub unsafe extern "C" fn collect(out: *mut [u32; 5]) { *out = display::home::roots(); }
#[no_mangle]
pub unsafe extern "C" fn still() -> bool { display::home::launcher_still() }
#[no_mangle]
pub unsafe extern "C" fn refresh(i: usize, root: u32) { display::home::refresh(i, root); }
"""


def link_tree(m, objects):
    for i, (parent, children) in enumerate(objects.items()):
        attrs = 0x20040000 + i*256
        m.put(parent + 8, attrs)
        m.put(attrs, attrs + 80)
        m.put(attrs + 52, len(children))
        m.put(attrs + 80, *children)
        assert m.call("child_count", parent) == len(children)


def previews(m, test, objects, expected, notice):
    s = m.symbols
    _, cc, widget, ntf, _ = expected
    content = m.word(ntf + 4)
    pool, image, buf = s["dial_snapshot_pool"], 0x20053000, 0x20054000
    m.put(pool, buf)
    m.put(buf, 0x0F19, 480 << 16 | 336, 1008, 483840, 0x20060000)
    m.put(ntf + 28, 0, 0, 335, 479)
    m.put(image, s["home_img_class"], content)
    calls = []
    success, release = True, False

    def paint(root, fmt, target, _):
        assert fmt == 15 and target == buf
        calls.append(("draw", root))
        if release:
            m.put(notice + 60, 0)
        return int(success)

    def set_src(obj, source, *_):
        calls.append(("src", obj, source))
        m.put(obj + 0x34, source)

    m.model(s["surface_invalidate"], lambda obj, *_: calls.append(("invalidate", obj)))
    m.model(s["image_cache_drop"], lambda ptr, *_: calls.append(("drop", ptr)))
    m.model(s["lv_image_set_src"], set_src)
    m.model(0x0C9F3454, lambda *_: None)
    m.model(0x0C9F2CE4, lambda *_: None)
    m.model(0x1C065C58, paint)
    m.model(0x1C0733B8, lambda parent, *_: image if parent == content else 0)
    m.model(0x0C6F1C50, lambda *_: None)
    m.call(0x0C6F1D34)
    assert calls == [("draw", content), ("src", image, buf)]
    assert m.word(notice + 60) == image and m.word(pool + 76) & 1
    objects[content].append(image)
    link_tree(m, objects)

    def refresh(index=3, view=ntf):
        calls.clear()
        m.call(test["refresh"], index, view, limit=60000)
        return calls

    assert refresh(1, cc) == [("invalidate", cc)]
    assert refresh(2, widget) == [("invalidate", widget)]
    assert not refresh(1, widget) and not refresh(3, image)
    assert refresh() == [("draw", ntf), ("drop", buf), ("src", image, buf)]
    for addr, value in ((buf, 0x1019), (buf + 12, 483839), (buf + 16, 0xFFFFFFFC),
                        (buf + 8, 1000), (buf + 4, 336 << 16 | 480), (pool + 76, 0),
                        (image + 52, 0xFFFFFFFC), (image + 4, 0), (notice + 60, 0)):
        old = m.word(addr)
        m.put(addr, value)
        assert refresh() == [("invalidate", ntf)]
        m.put(addr, old)
    success = False
    assert refresh() == [("draw", ntf)]
    success, release = True, True
    assert refresh() == [("draw", ntf)]
    assert m.word(pool + 76) & 1  # A refresh must never return someone else's buffer.


def verify(ap):
    m = Firmware(ap)
    test = load_probe(m, PROBE, ["collect", "still", "refresh"],
                      platform_extra="pub mod p67_transitions { pub fn frame_idle() -> bool { unreachable!() } }")
    s = m.symbols
    main, notices = s["home_scene"], s["home_notifications"]
    scroll = set()
    objects = panels(m, scroll=scroll)
    ctx, pager, records, views = tiles(m, objects)
    control, notice = windows(m, objects, pager, views)
    app_node, page_node, app, out = (0x20050000 + 256*i for i in range(4))
    m.put(0x20116898, 0x00010001, 24, app_node, app_node)
    m.put(app_node, app, 1, 0, 4, page_node, page_node)
    m.put(page_node, main)
    m.put(app + 20, 16)
    m.cpu.mem_write(main + 45, b"\x11")
    m.cpu.mem_write(ctx + 6, b"\x01")
    launcher = m.call(0x0C6B54F8)
    m.put(s["launcher_root_slot"], launcher)
    link_tree(m, objects)
    cc, ntf = m.word(control + 4), m.word(notice + 8)
    expected = [launcher, cc, views[1], ntf, 0]

    def collect():
        m.call(test["collect"], out, limit=30000)
        return [m.word(out + i*4) for i in range(5)]

    assert collect() == expected, collect()
    for index in range(4):
        m.put(pager + 0x84, index)
        assert collect()[2] == views[2 if index == 2 else 1]
        scroll.add(m.word(s["home_panel_table"] + index * 20))
        assert m.call(test["still"], limit=30000) == 0
        scroll.clear()
        assert m.call(test["still"], limit=30000) == 1
    m.put(pager + 0x84, 0)
    scroll.add(pager)
    assert m.call(test["still"], limit=30000) == 0
    scroll.clear()
    previews(m, test, objects, expected, notice)
    for a, val, missing in (
        (s["launcher_root_slot"], cc, [0]),
        (s["home_control_context"], 0xFFFFFFFC, [1]),
        (control + 56, 0, [1]),
        (views[-1] + 52, records[0], [1]),
        (views[1] + 4, 0, [2]),
        (records[1] + 48, 0xFFFFFFFC, [2]),
        (records[1], s["home_control_create"], [2]),
        (pager + 0x88, 0xFFFFFFFC, [1, 2]),
        (pager + 0x90, 129, [1, 2]),
        (pager + 0xAC, 2 << 16, [1, 2]),
        (ntf, s["home_page_class"], [3]),
        (notice + 12, 0, [3]),
        (main + 0x44, 0, range(5)),
        (main + 0x38, 0, range(5)),
        (main + 20, 0x140001, range(5)),
        (page_node, notices, range(5)),
        (s["home_cross_root"], 0xFFFFF000, range(5)),
        (ctx + 4, 0, range(5)),
        (main + 44, 4 << 8, range(5)),
        (main + 44, 0x12 << 8, range(5)),
    ):
        old = m.word(a)
        m.put(a, val)
        assert collect() == [0 if i in missing else p for i, p in enumerate(expected)], hex(a)
        m.put(a, old)
    assert collect() == expected
    # A recycled tile uses both the descriptor back-reference and the current child array.
    m.put(views[1] + 52, records[2])
    m.put(records[2] + 48, views[1])
    assert collect()[2] == 0
    m.put(pager + 0x84, 2)
    assert collect()[2] == views[1]
    m.put(m.word(pager + 8) + 84, 0)
    assert collect()[2] == 0
    m.put(page_node, notices)
    m.cpu.mem_write(notices + 45, b"\x11")
    m.put(notices + 56, 0x20052000)
    assert collect() == [0, 0, 0, 0, 0x20052000]
    m.put(notices + 56, 0)
    assert collect() == [0] * 5
    print("P67 v4 Rust passed live cross view, recycled tiles, stale contexts, pause, scroll and teardown")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
