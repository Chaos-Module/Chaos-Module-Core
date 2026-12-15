"""Exercise the LVGL bindings on the exact 4.103.053 AP with modeled GUI leaves."""
import argparse
from pathlib import Path

from p67_v4_firmware import Firmware


def check_objects(m):
    parent, obj, attr, event = 0x20002000, 0x20002100, 0x20002200, 0x20002300
    calls = []
    classes = {
        "lvx_page_content_create": 0x2CDFAEC0,
        "lvx_label_create": 0x2CD87834,
        "lv_image_create": m.symbols["home_img_class"],
        "lv_bar_create": 0x2CD86EF0,
        "lv_obj_create": 0x2CD80EB0,
    }

    def allocate(cls, root, *_):
        calls.append((cls, root))
        return obj

    m.model(0x1C029684, allocate)
    m.model(0x1C029778, lambda target, *_: calls.append(("init", target)))
    for name, cls in classes.items():
        calls.clear()
        assert m.call(name, parent, 0xDEADBEEF) == obj
        assert calls == [(cls, parent), ("init", obj)], (name, calls)

    m.put(obj + 8, attr)
    m.put(attr + 0x34, 0xA43B0000)
    m.call("lv_obj_set_scroll_dir", obj, 12)
    m.call("lv_obj_set_scrollbar_mode", obj, 0)
    m.call("lv_obj_set_scrollbar_mode", obj, 0)
    assert m.word(attr + 0x34) == 0xA7380000
    m.call("lvx_object_add_flag", obj, 2)
    m.call("lvx_object_add_flag", obj, 4)
    m.call("lv_obj_clear_flag", obj, 2)
    assert m.word(obj + 0x2C) == 4
    m.call("lv_obj_remove_style_all", obj)
    m.call("lv_obj_remove_style_all", 0)
    listener = 0x20002C00
    m.put(attr + 16, 1)
    m.model(0x002C9638, lambda size, *_: listener if size == 12 else 0)
    m.model(0x002C9470, lambda head, entry, *_: calls.append((head, m.word(entry))))
    assert m.call("lv_obj_add_event_cb", obj, 0x20010001, 13, 0x20010020) == listener
    assert calls[-1] == (attr + 12, listener)
    assert [m.word(listener + offset) for offset in (0, 4, 8)] == [0x20010001, 0x20010020, 13]
    m.put(event, obj, parent, 0xCAFE800D)
    assert m.call("lv_event_get_code", event) == 13
    m.model(0x1C02F6DC, lambda target, *_: calls.append(("delete", target)))
    m.call("lvx_object_delete", obj)
    m.cpu.mem_write(obj + 0x33, b"\x10")
    m.call("lvx_object_delete", obj)
    assert calls.count(("delete", obj)) == 1
    display = 0x20002400
    m.put(display, 336, 480)
    m.put(0x20101320, display)
    for argument in (display, 0):
        assert m.call("lv_display_get_horizontal_resolution", argument) == 336
        assert m.call("lv_display_get_vertical_resolution", argument) == 480


def check_styles(m):
    obj = 0x20003000
    writes, fonts, styles = [], [], []
    m.model(0x002C3A60, lambda *_: 0)  # no local value yet
    m.model(m.symbols["home_style_set"], lambda *args: writes.append(args))
    m.call("lvx_object_set_size", obj, 129, 53)
    m.call("lvx_object_align", obj, 3, -19, 45)
    m.call("lv_obj_set_style_text_opa", obj, 141, 3)
    m.call("lv_obj_set_style_text_color", obj, 0xEF0149AB, 7)
    m.call("lv_obj_set_style_bg_opa", obj, 207, 4)
    m.call("lv_obj_set_style_bg_color", obj, 0xAA552211, 2)
    m.call("lv_obj_set_style_radius", obj, 23, 1)
    expected = [(1, 129, 0), (2, 53, 0), (10, 3, 0), (8, 0xFFFFFFED, 0), (9, 45, 0),
                (0x59, 141, 3), (0x58, 0x0149AB, 7), (0x1D, 207, 4),
                (0x1C, 0x552211, 2), (12, 23, 1)]
    assert writes == [(obj, *row) for row in expected], writes

    def font(family, size, weight, _):
        assert (family, weight) == (1, 0)
        fonts.append(size)
        return 0x20011000 + size * 4

    m.model(0x0C5960A0, lambda ptr, *_: styles.append(ptr))
    m.model(0x0C90A90C, font)
    m.model(0x0C596DD0, lambda ptr, value, *_: writes.append((ptr, value)))
    writes.clear()
    m.call(0x0C90976C, end=0x0C909874)
    assert fonts == list(range(40, 19, -2))
    assert writes == [(ptr, 0x20011000 + size * 4) for ptr, size in zip(styles, fonts, strict=True)]
    for size in (20, 24, 26, 28, 32, 36, 40):
        assert m.symbols[f"style_misans_medium_{size}"] == styles[fonts.index(size)]
    styles.clear()
    m.cpu.mem_write(0x20119C01, b"\x01")  # base style already initialized
    for leaf in (0x0C597018, 0x0C596930):
        m.model(leaf, lambda target, ptr, selector, _, pc=leaf: styles.append((pc, target, ptr, selector)))
    selected = m.symbols["style_misans_medium_28"]
    m.call("lvx_style_apply", obj, selected, 181, 0x20000)
    assert styles == [(pc, obj, ptr, 0x20000) for ptr in (0x20119C20, selected)
                      for pc in (0x0C597018, 0x0C596930)]
    assert writes[-1] == (obj, 0x59, 181, 0x20000)


def check_timers_and_bar(m, released):
    timer, cb, data, bar = 0x20004000, 0x20004101, 0x20004200, 0x20004300
    links, cancelled = [], []
    timers = iter((timer, 0))
    m.model(0x1C0616B8, lambda head, *_: next(timers) if head == 0x20101388 else 0)
    m.model(0x1C0696D8, lambda *_: 0xABCDE)
    m.model(0x1C061784, lambda head, ptr, *_: links.append((head, ptr)))
    assert m.call("lv_timer_create", cb, 17, data) == timer
    assert [m.word(timer + i * 4) for i in range(5)] == [17, 0xABCDE, cb, data, 0xFFFFFFFF]
    assert m.read(timer + 20, 1) == b"\x02"
    assert m.call("lv_timer_create", cb, 60, data) == 0
    m.call("lv_timer_del", timer)
    assert links == [(0x20101388, timer)] and released == [timer]
    assert m.read(0x20101396, 1) == b"\x01"

    m.model(0x1C05E258, lambda target, fn, *_: cancelled.append((target, fn)))
    m.call("lv_bar_set_range", bar, -5, 25)
    assert m.word(bar + 0x38) == 0xFFFFFFFB and m.word(bar + 0x3C) == 25
    for requested, actual in ((31, 25), (12, 12), (-10, -5)):
        m.call("lv_bar_set_value", bar, requested, 0)
        assert m.word(bar + 0x34) == actual & 0xFFFFFFFF
    assert cancelled == [(bar + 0x58, 0)] * 6
    m.call("lv_bar_set_range", bar, 100, 0)
    assert m.word(bar + 0x34) == 0 and m.read(bar + 0x54, 1) == b"\x01"


def check_label_and_image(m, released):
    label, text, buf, image, src = 0x20005000, 0x20005100, 0x20005200, 0x20005300, 0x20005400
    value = "固件 4.103.053\0".encode()
    m.cpu.mem_write(text, value)
    m.put(label + 0x34, 0x20005500)
    m.cpu.mem_write(label + 0x6C, b"\x08")
    refresh = []
    m.model(0x1C074F34, lambda target, *_: refresh.append(target))
    allocations = iter((buf, 0))
    m.model(0x1C066018, lambda size, *_: next(allocations) if size == len(value) else 0)
    # The language shaper and memory allocator are external to the label API.
    m.model(0x1C064714, lambda source, *_: len(value) if source == text else 0)
    m.model(0x1C064808, lambda source, dest, *_: m.cpu.mem_write(dest, m.read(source, len(value))))
    m.call("lvx_label_set_text", label, text)
    assert m.word(label + 0x34) == buf and m.read(buf, len(value)) == value
    assert m.read(label + 0x6C, 1) == b"\0" and refresh == [label] and 0x20005500 not in released
    m.call("lvx_label_set_text", label, text)
    assert released[-1] == buf and m.word(label + 0x34) == 0 and refresh == [label]

    m.put(src, 0x1019, 24 | (31 << 16), 96)
    m.put(image + 0x50, 256, 256)

    def image_header(source, header, *_):
        assert source == src
        m.cpu.mem_write(header, m.read(src, 12))
        return 1

    m.model(0x1C0370B4, image_header)
    m.model(0x1C02B418, lambda *_: None)
    m.model(0x1C073778, lambda *_: None)
    m.call("lv_image_set_src", image, src)
    assert m.word(image + 0x34) == src
    assert (m.word(image + 0x44), m.word(image + 0x48)) == (24, 31)
    cache = []
    m.put(0x20101458, 0x20006000, 0x20006080)
    m.model(0x1C05D9B0, lambda handle, key, _, __: cache.append((handle, m.read(key, 12))))
    m.call("image_cache_drop", src)
    assert [row[0] for row in cache] == [0x20006080, 0x20006000]
    assert cache[0][1][:4] == cache[1][1][4:8] == src.to_bytes(4, "little")


def verify(ap):
    m = Firmware(ap)
    released, invalidations = [], []
    m.model(0x1C066088, lambda ptr, *_: released.append(ptr))
    m.model(0x1C02B968, lambda obj, *_: invalidations.append(obj))
    check_objects(m)
    assert invalidations == [0x20002100]
    check_styles(m)
    check_timers_and_bar(m, released)
    check_label_and_image(m, released)
    print("P67 v4 AP passed LVGL classes, events, styles, fonts, scrolling, timers, bars, labels and image cache")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
