// SPDX-License-Identifier: Apache-2.0
//! N67 uses a packed BGR888 display buffer. Sample only the unobscured
//! watch face, then draw in display space using LVGL's live object clip.
use super::*;
use home::{child, flags, rect};
#[path = "../../cube_development/scene_pixels.rs"]
mod pixels;
use pixels::*;
type Filter = unsafe extern "C" fn(*mut u8, u32, u32) -> i32;
pub(crate) type SplitConfigure =
    extern "C" fn(u32, u32, u32, Option<Filter>, Option<Filter>, u32, u32) -> i32;
#[derive(Clone, Copy)]
struct Config {
    flags: u32,
    period: u32,
    button_period: u32,
    alpha: u32,
    back: Option<Filter>,
    glass: Option<Filter>,
}
static mut CONFIG: Option<Config> = None;
static mut BACK: u32 = 0;
static mut GLASS: u32 = 0;
static mut SOURCE: [u32; AREA] = [0; AREA];
static mut FILTERED: [u32; AREA] = [0; AREA];
static mut LAST: [u32; 2] = [0; 2];
static mut READY: [bool; 2] = [false; 2];
static mut DIRTY: [bool; 2] = [true; 2];
static mut SETTLED: bool = false;
static mut VIEWS: [u32; 16] = [0; 16];
type Stamp = (i32, i32, i32, i32, bool);
static mut PAINTED: [Option<Stamp>; 12] = [None; 12];
static mut SPRITES: [u32; 12] = [0; 12];
unsafe fn alloc(n: usize) -> u32 {
    let make: unsafe extern "C" fn(u32, usize) -> u32 = transmute(S.user_memalign);
    make(64, 64 + 4 * n)
}
unsafe fn discard(p: u32) {
    if p != 0 {
        home::drop_image(p);
        platform::unary(S.user_free, p as _)
    }
}
unsafe fn publish(p: u32, w: usize, h: usize) {
    home::drop_image(p);
    (p as *mut [u32; 3]).write([
        5 | ((w as u32) << 10) | ((h as u32) << 21),
        (w * h * 4) as u32,
        p + 64,
    ]);
    home::clean(p as *const u32)
}
pub(super) unsafe fn control_background() -> Option<(&'static [u32; SCREEN], i32, i32)> {
    let c = CONFIG?;
    if !READY[0] || BACK == 0 || VIEWS[1] == 0 {
        return None;
    }
    let (x, y, _, _) = rect(VIEWS[1]);
    let (x, y) = origin(c, x, y);
    Some((&*((BACK + 64) as *const [u32; SCREEN]), x, y))
}
fn origin(c: Config, x: i32, y: i32) -> (i32, i32) {
    if c.period != 0 || c.flags & 64 != 0 {
        (0, 0)
    } else {
        (x, y)
    }
}
unsafe extern "C" fn paint(e: *mut c_void) {
    let p = platform::motion_event_object(e) as u32;
    let Some(i) = (&*ptr::addr_of!(VIEWS)).iter().position(|o| *o == p) else {
        return;
    };
    let code = platform::lv_event_get_code(e);
    if code == 35 {
        VIEWS[i] = 0;
        return;
    }
    let Some(c) = CONFIG else { return };
    if code != 22 {
        return;
    }
    let (x, y, w, h) = rect(p);
    if i < 4 {
        if READY[0] {
            let (a, b) = origin(c, x, y);
            home::draw(e, BACK, a, b, W as u32, H as u32, 256)
        }
        return;
    }
    let sprite = SPRITES[i - 4];
    if !READY[1] || sprite == 0 {
        return;
    }
    let Some(size) = Sprite::new(w, h, if i == 4 { 40 } else { 36 }) else {
        return;
    };
    if size.w * size.h > word(sprite, 12) as usize {
        return;
    }
    let checked = word(p, 32) & 1 != 0;
    let stamp = (x, y, w, h, checked);
    if PAINTED[i - 4] != Some(stamp) {
        let remask = PAINTED[i - 4]
            .is_none_or(|(_, _, a, b, was_checked)| a != w || b != h || was_checked || checked);
        let out = core::slice::from_raw_parts_mut((sprite + 64) as *mut u32, size.w * size.h);
        size.paint(out, &*((GLASS + 64) as *const [u32; ATLAS]), x, y, remask);
        for value in out {
            let a = *value >> 24;
            if a != 0 && a != 255 {
                let v = *value;
                let channel = |s: u32| (((v >> s) & 255) * 255 / a).min(255) << s;
                *value = a << 24 | channel(0) | channel(8) | channel(16)
            }
            if checked {
                *value = (*value & 0xffffff) | (((*value >> 24) * (100 - c.alpha) / 100) << 24)
            }
        }
        publish(sprite, size.w, size.h);
        PAINTED[i - 4] = Some(stamp);
    }
    home::draw(
        e,
        sprite,
        x,
        y,
        size.w as u32,
        size.h as u32,
        256 * size.scale as u32,
    )
}
unsafe fn bind(i: usize, p: u32) {
    let old = VIEWS[i];
    if old == p && (p != 0 || i < 4 || SPRITES[i - 4] == 0) {
        return;
    }
    if old != 0 {
        home::unlisten(old, paint);
        home::invalidate(old);
        VIEWS[i] = 0
    }
    if i >= 4 {
        discard(SPRITES[i - 4]);
        SPRITES[i - 4] = 0;
        PAINTED[i - 4] = None
    }
    if p == 0 || !live_record(p, 36) {
        return;
    }
    if i >= 4 {
        let (_, _, w, h) = rect(p);
        let Some(sz) = Sprite::new(w, h, 36) else {
            return;
        };
        if sz.w * sz.h > 288 * 144 {
            return;
        }
        let a = alloc(sz.w * sz.h);
        if a == 0 {
            return;
        }
        SPRITES[i - 4] = a;
        ((a + 12) as *mut usize).write(sz.w * sz.h)
    }
    if home::listen(p, paint, 0) {
        VIEWS[i] = p;
        home::invalidate(p)
    } else if i >= 4 {
        discard(SPRITES[i - 4]);
        SPRITES[i - 4] = 0;
        PAINTED[i - 4] = None
    }
}
unsafe fn reset() {
    selector::release();
    trim::poll(0, 0);
    for i in 0..16 {
        bind(i, 0)
    }
    discard(BACK);
    discard(GLASS);
    BACK = 0;
    GLASS = 0;
    CONFIG = None;
    READY = [false; 2];
    DIRTY = [true; 2];
    SETTLED = false
}
pub(crate) extern "C" fn configure_split(
    owner: u32,
    flags: u32,
    period: u32,
    back: Option<Filter>,
    glass: Option<Filter>,
    alpha: u32,
    button_period: u32,
) -> i32 {
    unsafe {
        if !permitted(owner)
            || [back, glass]
                .into_iter()
                .flatten()
                .any(|f| !cube_runtime::valid_handler(owner, f as usize))
        {
            return -13;
        }
        if flags > 1023
            || alpha > 100
            || flags & 0xa0 == 0xa0
            || (flags & 15 != 0 && flags & 64 == 0) != back.is_some()
            || (flags & 48 != 0) != glass.is_some()
            || [period, button_period]
                .iter()
                .any(|v| *v != 0 && !(100..=5000).contains(v))
        {
            return -22;
        }
        let bg = if flags & 15 != 0 {
            let p = alloc(SCREEN);
            if p == 0 {
                return -12;
            }
            p
        } else {
            0
        };
        let buttons = if glass.is_some() {
            let p = alloc(ATLAS);
            if p == 0 {
                discard(bg);
                return -12;
            }
            p
        } else {
            0
        };
        reset();
        if flags & 255 != 0 {
            BACK = bg;
            GLASS = buttons;
            CONFIG = Some(Config {
                flags,
                period,
                button_period,
                alpha,
                back,
                glass,
            });
            poll()
        }
        0
    }
}
unsafe fn sample() -> Option<bool> {
    let display = word(S.display_default_slot as u32, 0);
    if !live_record(display, 40) {
        return None;
    }
    let driver = word(display, 0);
    if !live_record(driver, 24) || word(driver, 0) != 0x1e00150 {
        return None;
    }
    let buf = word(driver, 12);
    if !live_record(buf, 16)
        || word(buf, 0) != 0x20000000
        || word(buf, 8) != 0x20000000
        || word(buf, 12) != SCREEN as u32
    {
        return None;
    }
    let mut changed = false;
    for i in 0..AREA {
        let offset = ((i / SAMPLE_W * 4 + 2) * W + i % SAMPLE_W * 4 + 2) * 3;
        let p = (0x20000000 + offset) as *const u8;
        let v = u32::from_le_bytes([
            p.read_volatile(),
            p.add(1).read_volatile(),
            p.add(2).read_volatile(),
            255,
        ]);
        changed |= v != SOURCE[i];
        SOURCE[i] = v
    }
    Some(changed)
}
pub(super) unsafe fn poll() {
    let Some(c) = CONFIG else { return };
    let roots = home::roots();
    if roots[0] == 0 {
        SETTLED = false;
        return;
    }
    for i in 0..4 {
        bind(i, if c.flags & (1 << i) != 0 { roots[i] } else { 0 })
    }
    let g = home::grid();
    let button = word(g, 72);
    bind(
        4,
        if c.flags & 32 != 0 && home::parent(button) == roots[0] {
            button
        } else {
            0
        },
    );
    if c.flags & 128 != 0 {
        selector::poll(button, roots[0])
    }
    trim::poll(
        if c.flags & 2 != 0 { roots[1] } else { 0 },
        if c.flags & 8 != 0 { roots[3] } else { 0 },
    );
    let list = child(roots[1], 2);
    for i in 0..11 {
        let p = child(child(list, i), 0);
        bind(
            5 + i as usize,
            if c.flags & 16 != 0 && is(p, 0x2c67d8ac) {
                p
            } else {
                0
            },
        )
    }
    let dial = roots[4];
    let clear = activity::current_ids() == 0x100000
        && rect(dial) == (0, 0, 336, 480)
        && flags(dial) & 1 == 0
        && roots[..4].iter().all(|&p| {
            let (x, y, w, h) = rect(p);
            w <= 0 || h <= 0 || x >= 336 || y >= 480 || x + w <= 0 || y + h <= 0
        });
    let was = SETTLED;
    SETTLED = clear;
    if !clear || !was {
        return;
    }
    let now = platform::motion_milliseconds().unwrap_or(0);
    let due =
        |i: usize, period: u32| !READY[i] || period > 0 && now.wrapping_sub(LAST[i]) >= period;
    let back = BACK != 0 && due(0, if c.flags & 64 != 0 { 250 } else { c.period });
    let glass = GLASS != 0 && due(1, c.button_period);
    if !back && !glass {
        return;
    }
    match sample() {
        None => return,
        Some(true) => DIRTY = [true; 2],
        Some(false) => {}
    }
    if back {
        LAST[0] = now
    }
    if glass {
        LAST[1] = now
    }
    if back && DIRTY[0] {
        FILTERED = SOURCE;
        let pixels = &mut *ptr::addr_of_mut!(FILTERED);
        if c.back
            .is_none_or(|f| f(pixels.as_mut_ptr().cast(), SAMPLE_W as u32, SAMPLE_H as u32) == 0)
        {
            let out = &mut *((BACK + 64) as *mut [u32; SCREEN]);
            expand::<1>(pixels, out);
            publish(BACK, W, H);
            READY[0] = true;
            DIRTY[0] = false
        }
    }
    if glass && DIRTY[1] {
        let atlas = &mut *((GLASS + 64) as *mut [u32; ATLAS]);
        expand::<2>(&*ptr::addr_of!(SOURCE), atlas);
        if c.glass
            .is_some_and(|f| f(atlas.as_mut_ptr().cast(), (W / 2) as u32, (H / 2) as u32) == 0)
        {
            READY[1] = true;
            DIRTY[1] = false;
            PAINTED = [None; 12]
        }
    }
}
