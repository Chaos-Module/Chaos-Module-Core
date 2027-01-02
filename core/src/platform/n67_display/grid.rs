// SPDX-License-Identifier: Apache-2.0
//! Reuse the native launcher's resource and click handlers. The camera
//! draws through a sibling clipped to the native launcher viewport.
use super::*;
use home::{child, count, flags, parent};
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Frame {
    x: i32,
    y: i32,
    d: i32,
    visible: u32,
}
pub(crate) type Model = unsafe extern "C" fn(u32, u32, i32, i32, *mut Frame) -> u32;
static mut MODEL: Option<Model> = None;
static mut CURVES: Option<[u32; 126]> = None;
static mut ORIGINAL: Option<[u32; 126]> = None;
static mut GRID: u32 = 0;
static mut LAYER: u32 = 0;
static mut TIMER: *mut c_void = ptr::null_mut();
static mut KEY: Option<chaos_ui::LauncherKey> = None;
static mut LAST: Option<(i32, i32)> = None;
static mut FOREGROUND: u32 = 0;
static mut DYNAMIC: bool = false;
static mut REV: u32 = 0;
static mut TOP: i32 = 480;
static mut OUTGOING: bool = false;
static mut LAST_FRAME: Option<u32> = None;
static mut SPRING: bool = false;
unsafe fn elapsed() -> i32 {
    if !SPRING || !action(7) {
        LAST_FRAME = None;
        return 0;
    }
    let stamp = platform::native_modules::monotonic_ms().map(|v| v as u32);
    match (ptr::replace(ptr::addr_of_mut!(LAST_FRAME), stamp), stamp) {
        (Some(a), Some(b)) => b.wrapping_sub(a).clamp(1,64) as i32,
        _ => 0,
    }
}
unsafe fn send(op: u32, n: u32, x: i32, y: i32, f: *mut Frame) -> u32 {
    MODEL.map_or(0, |cb| cb(op, n, x, y, f))
}
unsafe fn action(op: u32) -> bool {
    send(op, 0, 0, 0, ptr::null_mut()) != 0
}
unsafe fn frame(i: u32, n: u32) -> Option<Frame> {
    let mut f = Frame::default();
    send(9, i, n as i32, 0, &mut f);
    (f.visible == 1
        && (1..=336).contains(&f.d)
        && f.x.unsigned_abs() < 1024
        && f.y.unsigned_abs() < 1024)
        .then_some(f)
}
pub(super) unsafe fn app_id(p: u32) -> u32 {
    if !is(p, home::IMAGE) || parent(p) != home::grid() {
        return 0;
    }
    let s = word(p, 8);
    if !live_record(s, 28) || !live_record(word(s, 12), 12 * (half(s, 26) & 63)) {
        return 0;
    }
    let get: unsafe extern "C" fn(u32) -> u16 = transmute(S.launcher_icon_id);
    get(p) as u32
}
unsafe fn stop_timer() {
    LAST_FRAME = None;
    if !TIMER.is_null() {
        platform::lv_timer_del(TIMER);
        TIMER = ptr::null_mut()
    }
}
unsafe fn start_timer() {
    if TIMER.is_null() {
        TIMER = platform::lv_timer_create(tick, if SPRING { 16 } else { 20 }, ptr::null_mut())
    }
}
unsafe fn update() {
    if LAYER == 0 || GRID == 0 || GRID != home::grid() || !frame_idle() {
        return;
    }
    TOP = coord(parent(GRID), 1);
    if DYNAMIC {
        let mut key = Frame::default();
        OUTGOING = send(17, count(GRID), TOP, 0, &mut key) == 2;
        if TOP == 0 && action(7) {
            start_timer();
        }
        if let Some(k) = (&mut *ptr::addr_of_mut!(KEY)).as_mut() {
            k.place(
                &crate::components::backend(),
                key.x.clamp(-336, 672),
                key.y.clamp(-480, 960),
                if key.visible == 1 {
                    key.d.clamp(0, 160)
                } else {
                    0
                },
            )
        }
    }
    home::invalidate(LAYER);
}
unsafe extern "C" fn tick(_: *mut c_void) {
    if LAYER == 0 || GRID == 0 || GRID != home::grid() || !frame_idle() {
        stop_timer();
        return;
    }
    if send(6, count(GRID), elapsed(), 0, ptr::null_mut()) != 0 || TOP != coord(parent(GRID), 1) {
        update()
    }
    if !action(7) && matches!(LAST, None) {
        stop_timer()
    }
}
unsafe extern "C" fn on_layer(e: *mut c_void) {
    let obj = platform::motion_event_object(e) as u32;
    if obj != LAYER {
        return;
    }
    let code = platform::lv_event_get_code(e);
    if code == 35 {
        LAYER = 0;
        KEY = None;
        LAST = None;
        stop_timer();
        return;
    }
    if GRID == 0 || GRID != home::grid() || matches!(MODEL, None) {
        return;
    }
    let n = count(GRID);
    if !(1..=128).contains(&n) {
        return;
    }
    match code {
        22 => {
            let (x, y, _, _) = home::rect(obj);
            // These six sprites belong to the outgoing hub. No hit targets,
            // persistent resource pointers or extra LVGL objects are created.
            if DYNAMIC && OUTGOING {
                for slot in 0..6 {
                    let mut f = Frame::default();
                    let idx = send(18, slot, 0, 0, &mut f).wrapping_sub(1);
                    if idx >= n || !(1..=255).contains(&f.visible) || !(4..=160).contains(&f.d)
                        || f.x.unsigned_abs() > 512 || f.y.unsigned_abs() > 640 { continue; }
                    let icon = child(GRID, idx);
                    let Some(src) = home::notice_source(icon) else { continue };
                    let w = half(icon, 44);
                    if w > 0 {
                        home::draw_alpha(e,src,x+f.x-f.d/2,y+f.y-f.d/2,w,half(icon,46),
                            (f.d as u32 * 256).div_ceil(w),f.visible as u8);
                    }
                }
            }
            for i in 0..n {
                let Some(f) = frame(i, n) else { continue };
                let icon = child(GRID, i);
                let Some(src) = home::notice_source(icon) else {
                    continue;
                };
                let w = half(icon, 44);
                let h = half(icon, 46);
                if w > 0 {
                    home::draw(
                        e,
                        src,
                        x + f.x - f.d / 2,
                        y + f.y - f.d / 2,
                        w,
                        h,
                        (f.d as u32 * 256).div_ceil(w),
                    )
                }
            }
        }
        1 => {
            LAST_FRAME = None;
            LAST = platform::touch_point(e);
            if let Some((x, y)) = LAST {
                send(1, 0, x, y, ptr::null_mut());
                start_timer()
            }
        }
        2 => {
            if let (Some((a, b)), Some((x, y))) = (LAST, platform::touch_point(e)) {
                LAST = Some((x, y));
                if (x, y) != (a, b) && send(2, n, x - a, y - b, ptr::null_mut()) != 0 {
                    update()
                }
                let chain = send(8, 0, 0, 0, ptr::null_mut());
                if chain != 0 {
                    platform::lvx_object_add_flag(obj as _, if chain == 1 { 0x100 } else { 0x200 })
                }
            }
        }
        3 | 8 => {
            let pos = LAST;
            LAST = None;
            platform::lv_obj_clear_flag(obj as _, 0x300);
            if code != 8 {
                action(4);
                update();
                return;
            }
            action(3);
            start_timer();
            if !action(5) {
                return;
            }
            let Some((x, y)) = pos else { return };
            for i in (0..n).rev() {
                let Some(f) = frame(i, n) else { continue };
                if (x - f.x).pow(2) + (y - f.y).pow(2) > (f.d / 2).pow(2) {
                    continue;
                }
                let icon = child(GRID, i);
                if app_id(icon) == 0 || !matches!(word(GRID, 0x880), 1..=3) {
                    return;
                }
                let click: unsafe extern "C" fn(u32, u32, u32) -> i32 = transmute(S.lv_event_send);
                click(icon, 4, 0);
                return;
            }
        }
        _ => (),
    }
}
unsafe extern "C" fn scroll(_: *mut c_void) {
    if LAYER != 0 && GRID != 0 && GRID == home::grid() {
        start_timer()
    }
}
unsafe extern "C" fn gone(e: *mut c_void) {
    if platform::motion_event_object(e) as u32 == GRID {
        GRID = 0;
        ORIGINAL = None;
        stop_timer()
    }
}
unsafe fn release() {
    stop_timer();
    layout_button::release();
    let g = GRID;
    if is(g, 0x2c69e840) && live_record(g, 0x890) {
        if let Some(old) = ORIGINAL {
            let dest = (g + 100) as *mut [u32; 126];
            if Some(dest.read()) == CURVES {
                dest.write(old);
                home::invalidate(g)
            }
        }
        if matches!(ORIGINAL, None) {
            platform::lv_obj_clear_flag(g as _, 1);
            let root = parent(parent(g));
            if root != 0 {
                home::unlisten(root, scroll)
            }
        }
        home::unlisten(g, gone);
    }
    if LAYER != 0 {
        platform::lvx_object_delete(LAYER as _)
    }
    GRID = 0;
    LAYER = 0;
    KEY = None;
    ORIGINAL = None;
    LAST = None;
    REV = 0;
}
pub(super) unsafe fn poll() {
    // Deletion events may retire both objects between two UI ticks.
    if GRID == 0 || LAYER == 0 {
        layout_button::release();
    }
    if matches!(MODEL, None) && matches!(CURVES, None) {
        return;
    }
    let g = home::grid();
    let n = count(g);
    if (GRID != 0 && LAYER == 0 && matches!(MODEL, Some(_)))
        || g != GRID
        || (LAYER != 0 && (GRID == 0 || matches!(MODEL, None)))
    {
        release()
    }
    if g == 0 || !(1..=128).contains(&n) || !matches!(word(g, 0x880), 1..=3) {
        return;
    }
    if GRID == 0 {
        if flags(g) & 1 != 0 || !home::listen(g, gone, 35) {
            return;
        }
        GRID = g;
        if let Some(c) = CURVES {
            let dest = (g + 100) as *mut [u32; 126];
            let old = dest.read();
            if old[0] != 0
                || old[1] != 60f32.to_bits()
                || old[3] != 168f32.to_bits()
                || old[5] != 276f32.to_bits()
            {
                release();
                return;
            }
            ORIGINAL = Some(old);
            dest.write(c);
            home::invalidate(g);
            return;
        }
        let root = parent(g);
        if root == 0 || parent(root) == 0 {
            release();
            return;
        }
        let p = platform::object_create(root as _);
        if p.is_null() {
            release();
            return;
        }
        platform::object_remove_styles(p);
        platform::lvx_object_set_size(p, 336, 480);
        platform::lvx_object_align(p, 1, 0, 0);
        platform::lv_obj_clear_flag(p, 0x4310);
        platform::lvx_object_add_flag(p, 2 | 0x40000);
        if !home::listen(p as _, on_layer, 0) {
            platform::lvx_object_delete(p);
            release();
            return;
        }
        LAYER = p as u32;
        home::listen(parent(root), scroll, 11);
        if DYNAMIC {
            KEY = chaos_ui::LauncherKey::create(
                &crate::components::backend(),
                p,
                platform::lvx_object_delete,
            );
        }
        platform::lvx_object_add_flag(g as _, 1);
    }
    if LAYER == 0 {
        return;
    }
    // Only a replacement honeycomb has a layer. Curve-only layouts keep
    // the original grid and its native layout selector.
    layout_button::sync(g, LAYER);
    let mut rev = 0u32;
    for i in 0..n {
        let icon = child(g, i);
        rev = rev.rotate_left(5) ^ icon ^ home::notice_source(icon).unwrap_or(0)
    }
    if REV != rev {
        REV = rev;
        for i in 0..n {
            send(15, i, app_id(child(g, i)) as i32, n as i32, ptr::null_mut());
        }
        update()
    }
    let id = activity::current_ids() >> 16;
    if id != FOREGROUND {
        FOREGROUND = id;
        if id != 16 && id != 0 && send(16, id, 0, 0, ptr::null_mut()) != 0 {
            update()
        }
    }
    if TOP != coord(parent(g), 1) {
        update()
    }
    if TOP == 0 && (action(7) || matches!(LAST, Some(_))) {
        start_timer()
    }
}
pub(crate) unsafe extern "C" fn register(owner: u32, curves: *const f32, cb: Option<Model>) -> i32 {
    if !permitted(owner)
        || cb.is_some_and(|f| !curves.is_null() || !cube_runtime::valid_handler(owner, f as usize))
    {
        return -13;
    }
    let data = if curves.is_null() {
        None
    } else {
        if !data_range(curves as usize, 504) {
            return -22;
        }
        let c = curves.cast::<[u32; 126]>().read();
        if c.iter()
            .enumerate()
            .any(|(i, v)| v & 0x7fffffff > (if i % 2 == 0 { 16f32 } else { 4096f32 }).to_bits())
        {
            return -22;
        }
        Some(c)
    };
    release();
    MODEL = cb;
    CURVES = data;
    let request = send(0, 0, 2, 0, ptr::null_mut());
    DYNAMIC = request == 3;
    SPRING = matches!(request, 2 | 3);
    OUTGOING = false;
    LAST_FRAME = None;
    poll();
    0
}
