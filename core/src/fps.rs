// SPDX-License-Identifier: Apache-2.0
//! Owner-scoped system overlay for the frame-meter Cube on P67 .043.
//! No reference to a Chaos page: only module release retires the service.
use crate::{components, cube_runtime, platform::{self, watch_display as display}, ui};
use core::{ffi::c_void, ptr};

type Obj = *mut c_void;
pub(crate) type Sample = unsafe extern "C" fn(u32, u32) -> u32;
const DRAW_MAIN_END: u32 = 25;
const D: i32 = 64;
const MARGIN: i32 = 6;
const W: i32 = ui::SCREEN_W;
const H: i32 = ui::SCREEN_H;
const PRESS_LOCK: u32 = 1 << 13;
const REPORT: u32 = 250;
const UNKNOWN: u32 = u32::MAX;

// All fields below live on the LVGL UI owner. The module callback is
// validated once at registration and cleared before the image is retired.
static mut OWNER: u32 = 0;
static mut SAMPLE: Option<Sample> = None;
static mut ROOT: Obj = ptr::null_mut();
static mut SENSOR: Obj = ptr::null_mut();
static mut BALL: Obj = ptr::null_mut();
static mut LABEL: Obj = ptr::null_mut();
static mut TIMER: Obj = ptr::null_mut();
static mut PAINTED: bool = false;
static mut COUNT: u32 = 0;
static mut START: u32 = 0;
static mut LAST: u32 = UNKNOWN;
static mut X: i32 = W - D - MARGIN;
static mut Y: i32 = 108;
static mut GRIP: Option<(i32, i32)> = None;
static mut RETRY: u8 = 0;

unsafe extern "C" fn draw(event: Obj) {
    // Multiple dirty tiles between UI turns still represent one draw pass.
    if !SENSOR.is_null() && platform::motion_event_object(event) == SENSOR {
        PAINTED = true;
    }
}

unsafe fn position(x: i32, y: i32) {
    let x = x.clamp(MARGIN, W - D - MARGIN);
    let y = y.clamp(52, H - D - 52);
    if x != X || y != Y {
        X = x;
        Y = y;
        platform::lvx_object_align(BALL, chaos_ui::ALIGN_TOP_LEFT, X, Y);
    }
}

unsafe fn dock() {
    let left = X + D / 2 < W / 2;
    position(if left { MARGIN } else { W - D - MARGIN }, Y);
    // Keep the ball's own redraws outside the sample area. The whole
    // opposite side, including the middle of every app, is monitored.
    let inset = MARGIN + D + 4;
    platform::lvx_object_align(SENSOR, chaos_ui::ALIGN_TOP_LEFT, if left { inset } else { 0 }, 0);
}

unsafe extern "C" fn drag(event: Obj) {
    if BALL.is_null() || platform::motion_event_object(event) != BALL { return; }
    match platform::lv_event_get_code(event) {
        1 => GRIP = platform::touch_point(event).map(|(x, y)| (x - X, y - Y)),
        2 => {
            if let (Some((dx, dy)), Some((x, y))) = (GRIP, platform::touch_point(event)) {
                position(x - dx, y - dy);
            }
        }
        3 | 8 => {
            if ptr::replace(ptr::addr_of_mut!(GRIP), None).is_some() { dock(); }
        }
        _ => {}
    }
}

unsafe extern "C" fn tick(timer: Obj) {
    if timer.is_null() || timer != TIMER || LABEL.is_null() { return; }
    if display::power() != 2 { return; }
    let Some(now) = platform::motion_milliseconds() else { return; };
    if ptr::replace(ptr::addr_of_mut!(PAINTED), false) { COUNT += 1; }
    let elapsed = now.wrapping_sub(START);
    if elapsed < REPORT { return; }
    START = now;
    let frames = ptr::replace(ptr::addr_of_mut!(COUNT), 0);
    let Some(sample) = SAMPLE else { return; };
    let fps = sample(elapsed, frames);
    if timer != TIMER || fps == LAST || LABEL.is_null() { return; }
    LAST = fps;
    let mut text = [0u8; 12];
    if fps == 0 || fps > 999 {
        text[..2].copy_from_slice(b"--");
    } else {
        crate::metrics::write_u32(&mut text, fps);
    }
    platform::lvx_label_set_text(LABEL, text.as_ptr());
}

unsafe fn clear() {
    ROOT = ptr::null_mut();
    SENSOR = ptr::null_mut();
    BALL = ptr::null_mut();
    LABEL = ptr::null_mut();
    GRIP = None;
    PAINTED = false;
    let timer = ptr::replace(ptr::addr_of_mut!(TIMER), ptr::null_mut());
    if !timer.is_null() { platform::lv_timer_del(timer); }
}

unsafe extern "C" fn deleted(event: Obj) {
    let object = platform::motion_event_object(event);
    if !object.is_null() && object == ROOT {
        clear();
        crate::motion::forget_tree(object);
    }
}

unsafe fn close() {
    let root = ROOT;
    clear();
    if !root.is_null() { platform::lvx_object_delete(root); }
}

unsafe fn start() -> bool {
    if !ROOT.is_null() || display::power() != 2 { return true; }
    let Some(now) = platform::motion_milliseconds() else { return false; };
    let b = components::backend();
    let surface = chaos_ui::floating::surface;
    let root = surface(&b, display::layer(), W, H, 0, 0, false);
    if root.is_null() { return false; }
    ROOT = root;
    platform::lv_obj_set_style_bg_opa(root, 0, 0);
    (b.object_add_flag)(root, platform::LV_OBJ_FLAG_FLOATING);
    (b.object_align)(root, chaos_ui::ALIGN_TOP_LEFT, 0, 0);
    let sensor = surface(&b, root, W - MARGIN - D - 4, H, 0, 0, false);
    let ball = surface(&b, root, D, D, D / 2, 0x16211f, true);
    if sensor.is_null() || ball.is_null() { close(); return false; }
    SENSOR = sensor;
    BALL = ball;
    platform::lv_obj_set_style_bg_opa(sensor, 0, 0);
    platform::lv_obj_set_style_bg_opa(ball, 226, 0);
    (b.object_add_flag)(ball, PRESS_LOCK);
    (b.object_align)(ball, chaos_ui::ALIGN_TOP_LEFT, X, Y);
    dock();
    let title = |text: &[u8], y, size, color| {
        let label = chaos_ui::label(&b, ball, chaos_ui::LabelSpec {
            text, size, color, centered: true, x: 0, y,
        });
        if !label.is_null() {
            (b.object_clear_flag)(label, chaos_ui::FLAG_CLICKABLE | chaos_ui::FLAG_SCROLLABLE);
        }
        label
    };
    LABEL = title(b"--\0", 5, 28, 0x72f0c0);
    if LABEL.is_null() || title(b"FPS\0", 37, 16, 0xe1efeb).is_null()
        || !platform::subscribe(root, deleted as *const () as _, platform::LIST_INDICATOR_EVENTS.1, ptr::null_mut())
        || !platform::subscribe(sensor, draw as *const () as _, DRAW_MAIN_END, ptr::null_mut())
    {
        close();
        return false;
    }
    for code in [1, 2, 3, 8] {
        if !platform::subscribe(ball, drag as *const () as _, code, ptr::null_mut()) {
            close();
            return false;
        }
    }
    START = now;
    COUNT = 0;
    LAST = 0;
    PAINTED = false;
    if let Some(sample) = SAMPLE { sample(0, 0); }
    TIMER = platform::lv_timer_create(tick, 8, ptr::null_mut());
    if TIMER.is_null() { close(); return false; }
    true
}

pub(crate) unsafe fn release(owner: u32) {
    if owner != 0 && owner == OWNER {
        SAMPLE = None;
        OWNER = 0;
        RETRY = 0;
        close();
    }
}

pub(crate) unsafe fn maintain() {
    if OWNER == 0 { return; }
    if !cube_runtime::live_owner(OWNER) { release(OWNER); return; }
    if display::power() != 2 {
        if !ROOT.is_null() { close(); }
        RETRY = 0;
    } else if ROOT.is_null() {
        if RETRY != 0 { RETRY -= 1; }
        else if !start() { RETRY = 6; }
    }
}

pub(crate) extern "C" fn configure(owner: u32, callback: Option<Sample>) -> i32 {
    unsafe {
        if !cube_runtime::service_owner(owner) { return -13; }
        let Some(index) = cube_runtime::owner_index(owner) else { return -13; };
        if crate::cube_intake::service_role(index) != 9 { return -13; }
        let Some(sample) = callback else { release(owner); return 0; };
        if !cube_runtime::valid_handler(owner, sample as usize) || cube_runtime::stopping(owner) {
            return -13;
        }
        if OWNER != 0 && OWNER != owner { return -16; }
        OWNER = owner;
        SAMPLE = Some(sample);
        if !start() { release(owner); return -12; }
        0
    }
}
