"""Exercise production QuickApp dispatch and UI ownership in an isolated ARM CPU."""
import argparse
from pathlib import Path
import struct

from unicorn.arm_const import UC_ARM_REG_SP
from p67_v4_firmware import Firmware
from p67_v4_rust import load_probe
from run_p67_v4_quickapp import setup, OFFSETS, PAGE, PROXY, NODE, ROOT, ID, ICON, REQUEST, PAGES
from run_p67_v4_frame import power
from run_p67_v4_animation import defaults

PROBE = """
use platform::p67_transitions as transitions;
const _: unsafe fn() -> bool = transitions::frame_idle;
const _: unsafe fn() -> [u32; 4] = transitions::cursor_page;
const _: unsafe fn() -> u32 = transitions::foreground_resource_root;
mod app { pub fn app_id() -> u16 { 205 } }
#[path = "@CORE@/components.rs"] mod components;
#[path = "@CORE@/ui.rs"] mod ui;
#[path = "@CORE@/transition_runtime.rs"] mod transition_runtime;
#[no_mangle]
pub unsafe extern "C" fn configure(owner: u32, f: Option<platform::p67_transitions::Handler>) -> i32 {
    platform::p67_transitions::configure(owner, f)
}
"""
DISPLAY = """
pub mod p67_display {
    pub fn showing_dial() -> bool { false }
    pub fn power() -> u8 {
        unsafe { (crate::generated_symbols::SYMBOLS.power_state as *const u8).read_volatile() }
    }
}
"""
HANDLER, TIMER, EVENT, ANIM, OBJ, IMAGE, DISPLAY_ADDR, TOP, DATA, DRAW, FRONT, HOME = (
    0x20010000 + i * 0x1000 for i in range(12))


def verify(ap):
    m = Firmware(ap)
    s = m.symbols
    configure = load_probe(m, PROBE, ["configure"], shared_ui=True, platform_extra=DISPLAY,
                           platform_modules=("p67_transitions",))["configure"]
    stocks = setup(m)
    show_slot = s["transition_actions"] + 52
    original = m.word(show_slot)
    origin = s["transition_origin"]
    dispatches, creates, timers, handlers = [], [], [], []
    stamp, enabled, timer_ready = 1000, False, False

    def timer(callback, period, data, _):
        assert period == 20 and data == 0
        if timer_ready:
            timers.append(callback)
            return TIMER
        return 0

    def clock(clock_id, ptr, *_):
        assert clock_id == 1
        m.put(ptr, stamp // 1000, 0, (stamp % 1000) * 1000000)

    def show(app, arg, entry, out):
        dispatches.append((app, arg, entry, out, m.read(origin, 1)[0]))

    def handler(app, event, *_):
        handlers.append((app, event))
        return 200 if enabled else 0

    def register(owner=7, callback=HANDLER | 1):
        return m.call(configure, owner, callback, limit=200000)

    def callbacks():
        return tuple(m.word(PAGE + offset) for offset in OFFSETS)

    def leaf(index):
        def lifecycle(app, parent, arg, _):
            assert app == PAGE
            creates.append((index, parent, arg) if index == 0 else (index,))
            if index == 2 and enabled:
                m.put(FRONT, HOME)
            return 37
        return lifecycle

    m.model(HANDLER, handler)
    m.model(s["lv_timer_create"], timer)
    m.model(s["nuttx_clock_gettime"], clock)
    m.model(original, show)
    for i, address in enumerate(stocks):
        m.model(address, leaf(i))
    m.model(0x0C8FCC64, lambda *_: 0)
    assert register(0) == (-22 & 0xFFFFFFFF)
    for slot in (s["transition_manager"], s["transition_manager"] + 4, s["transition_actions"] + 116,
                 s["theme_registry"] + 28, show_slot):
        previous = m.word(slot)
        m.put(slot, 0xFFFFFFFC)
        assert register() == ((-16 if slot == show_slot else -95) & 0xFFFFFFFF)
        m.put(slot, previous)
    assert register() == (-12 & 0xFFFFFFFF) and m.word(show_slot) == original
    timer_ready = True
    assert register() == register() == 0
    assert register(8) == register(8, 0) == (-16 & 0xFFFFFFFF)
    assert len(timers) == 1
    wrapper = m.word(show_slot)
    assert wrapper != original
    m.call("transition_origin_set", 1)
    args = (ID, 0, REQUEST + 20, REQUEST + 32)
    m.put(REQUEST + 20, s["transition_enter"], 0, 0, s["transition_leave"], 0, 0)
    # Replaced, unrelated or incomplete descriptors must stay untouched.
    for slot, bad in ((PAGE, 0), (PAGE + 20, (ID+1) << 16), (PAGE + OFFSETS[2], 0x2000F001),
                      (PAGES + 8, PAGE + 1), (PAGES + 8, 0x2015FF80), (NODE + 60, 0xFFFFFFFC),
                      (NODE + 12, 0), (NODE + 20, 400)):
        old = m.word(slot)
        m.put(slot, bad)
        before = callbacks()
        m.call(wrapper, *args)
        assert callbacks() == before and dispatches.pop() == (*args, 1)
        m.put(slot, old)
    assert not handlers
    for _ in range(50):
        m.call(wrapper, *args)
        assert dispatches.pop() == (*args, 1)
        wrapped = callbacks()
        assert all(a != b for a, b in zip(stocks, wrapped))
        assert m.call(wrapped[0], PAGE, 22, 33) == 37
        for f in wrapped[1:]:
            m.call(f, PAGE)
        assert creates == [(0, 22, 33), (1,), (2,), (3,)]
        assert callbacks() == wrapped
        creates.clear()
    assert register(callback=0) == 0 and callbacks() == stocks and m.word(show_slot) == original
    assert register() == 0 and len(timers) == 1
    enabled = True
    handlers.clear()
    for mode, arg, third in ((1, 55, 0), (2, 0, 0), (1, 0, 9)):
        m.put(REQUEST + 4, ID << 16, mode, arg, 0, s["transition_enter"], 0, third,
              s["transition_leave"], 0, 0)
        assert m.call(0x0C86D2FC, REQUEST) == 1
        assert dispatches.pop() == (ID, arg, REQUEST+20, REQUEST+32, mode)
        assert not handlers and callbacks() == stocks

    # Populate only the display and rendering leaves needed by page_surface.
    pm = power(m)
    m.put(0x20101320, DISPLAY_ADDR)
    m.put(DISPLAY_ADDR + 0x2C8, TOP)
    m.put(HOME + 20, 16 << 16)
    m.put(FRONT, HOME)
    m.put(PROXY + 44, ROOT)
    m.cpu.mem_write(PROXY + 57, b"\1")
    m.cpu.mem_write(s["power_state"], b"\2")
    m.model(s["page_current"], lambda *_: m.word(FRONT))
    m.model(s["lv_obj_create"], lambda parent, *_: OBJ if parent == TOP else 0)
    m.model(s["lv_image_create"], lambda parent, *_: IMAGE if parent == OBJ else 0)
    events, images, animations, deleted, freed, faded = [], [], [], [], [], []
    for name in ("lv_obj_remove_style_all", "lvx_object_set_size", "lv_obj_set_style_bg_color",
                 "lv_obj_set_style_bg_opa", "lv_obj_clear_flag", "lvx_object_align",
                 "lvx_object_add_flag", "surface_invalidate"):
        m.model(s[name], lambda *_: 0)
    m.model(s["lv_obj_add_event_cb"], lambda obj, cb, code, data: events.append((obj, cb, code, data)))
    m.model(s["lv_image_set_src"], lambda obj, src, *_: images.append((obj, src)))
    m.model(s["child_count"], lambda obj, *_: int(obj in (TOP, ROOT)))
    m.model(s["child_at"], lambda obj, i, *_: OBJ if obj == TOP and not i else 0)
    m.model(s["lvx_object_delete"], lambda obj, *_: deleted.append(obj))
    m.model(s["home_style_set"], lambda obj, key, value, part: faded.append((obj, key, value, part)))
    m.model(s["transition_frame_finish"], lambda *_: 0)
    m.model(s["transition_buffer_create"], lambda w, h, fmt, st: DRAW if (w, h, fmt, st) == (336, 480, 15, 0) else 0)
    m.model(0x1C065C58, lambda root, fmt, dst, _: int((root, fmt, dst) == (ROOT, 15, DRAW)))
    m.model(s["image_cache_drop"], lambda src, *_: freed.append(("drop", src)))
    m.model(s["transition_buffer_destroy"], lambda src, *_: freed.append(("free", src)))

    def capture(*regs):
        sp = m.cpu.reg_read(UC_ARM_REG_SP)
        args = struct.unpack("<8I", m.read(sp, 32))
        assert args[1:3] == (200, 0) and args[5] == 0
        assert (m.word(args[4]), m.word(args[4] + 4)) == (67, 350)
        animations.append((regs, args[0], args[3], args[6]))

    def finish(closing):
        obj, cb, code, data = events.pop()
        assert (obj, code, data) == (OBJ, 0, 0)
        m.put(EVENT, OBJ, OBJ, 28)
        m.call(cb, EVENT)
        regs, scale, done, direction = animations.pop()
        assert (regs, scale, direction) == (((OBJ, 255, 0, 256), 204, 2) if closing
                                             else ((OBJ, 0, 255, 51), 256, 1))
        m.put(ANIM, OBJ)
        m.call(done, ANIM)

    def tick(ms):
        nonlocal stamp
        stamp += ms
        m.call(timers[0], TIMER, limit=200000)
        assert not m.word(pm)

    m.model(0x0C8710DC, capture)
    m.call("transition_init", DATA)
    m.put(DATA + 8, 51)
    m.put(DATA + 36, 67, 350)
    m.put(REQUEST + 4, ID << 16, 1, 0, 0, s["transition_enter"], DATA, 0, s["transition_leave"], 0, 0)
    assert m.call(0x0C86D2FC, REQUEST, limit=200000) == 1
    assert not dispatches and images == [(IMAGE, ICON)]
    finish(False)
    tick(239)
    assert not dispatches
    m.cpu.mem_write(DATA, b"\xA5" * 280)
    tick(1)
    app, arg, entry, out, mode = dispatches.pop()
    assert (app, arg, mode) == (ID, 0, 1) and m.read(origin, 1) == b"\x0a"
    expected = defaults()
    expected[2] = 51
    expected[9:13] = 67, 350, 200, 0
    assert m.word(entry) == s["transition_enter"] and m.word(entry + 8) == 0
    assert m.read(m.word(entry + 4), 280) == struct.pack("<70I", *expected)
    assert m.read(out, 12) == struct.pack("<III", s["transition_leave"], 0, 0)
    m.put(FRONT, PAGE)
    for delta in (20, 20, 20, 90, 90, 20, 20):
        tick(delta)
    assert faded == [(OBJ, 95, 255, 0), (OBJ, 95, 128, 0)] and deleted == [OBJ]
    m.call(callbacks()[2], PAGE, limit=200000)
    assert images[-1] == (IMAGE, DRAW)
    finish(True)
    tick(200)
    tick(20)
    assert deleted == [OBJ, OBJ] and not freed
    tick(20)
    assert freed == [("drop", DRAW), ("free", DRAW)]

    # Disabling restores only callbacks still held by this owner.
    m.put(PAGE + OFFSETS[1], HANDLER | 1)
    m.put(show_slot, HANDLER | 1)
    assert register() == (-16 & 0xFFFFFFFF)
    assert register(callback=0) == 0
    assert callbacks() == (stocks[0], HANDLER | 1, *stocks[2:])
    assert m.word(show_slot) == HANDLER | 1
    assert len(timers) == 1
    print("P67 v4 Rust passed 50 QuickApp lifecycles, native launch modes, shared UI, snapshot retirement and restoration")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
