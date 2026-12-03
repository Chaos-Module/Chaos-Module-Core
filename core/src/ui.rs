//! Presentation primitives shared by Chaos pages.
//!
//! Pages are built from design-exported images plus a small number of runtime
//! labels, so this module only needs to create images, labels, bars and clock
//! text — not a general widget toolkit.

#![allow(dead_code)]

use core::ffi::c_void;

use crate::generated_symbols::*;
use crate::platform;

pub const SCREEN_W: i32 = 336;
pub const SCREEN_H: i32 = 480;
/// Fixed header band, matching the design frame's title area.
pub const HEADER_H: i32 = 80;
/// Scrollable region below the header.
pub const CONTENT_H: i32 = SCREEN_H - HEADER_H;

pub const ASSET_HEADER: &[u8] = b"/data/chaos/assets/home_header.bin\0";
pub const ASSET_CONTENT: &[u8] = b"/data/chaos/assets/home_content.bin\0";

/// Colours used where a runtime value is drawn on top of a design image.
pub const COLOR_NONE: u32 = 0x000000;

unsafe fn finish(obj: *mut c_void, align: u32, x: i32, y: i32) {
    if obj.is_null() {
        return;
    }
    platform::lvx_object_align(obj, align, x, y);
}

/// Full-bleed image inside `parent`, anchored at the parent's top-left corner.
pub unsafe fn add_image(parent: *mut c_void, src: &[u8], x: i32, y: i32) -> *mut c_void {
    let img = platform::lv_image_create(parent);
    if img.is_null() {
        return img;
    }
    platform::lv_image_set_src(img, src.as_ptr().cast::<c_void>());
    // A page image is a bitmap, not a scroller: leaving SCROLLABLE set would let
    // it eat the swipe that the system uses for page navigation.
    platform::lv_obj_clear_flag(img, platform::LV_OBJ_FLAG_SCROLLABLE);
    finish(img, platform::LV_ALIGN_TOP_LEFT, x, y);
    img
}

/// Runtime text label. `style` is one of the firmware's MiSans style objects.
pub unsafe fn add_label(
    parent: *mut c_void,
    text: *const u8,
    style: usize,
    align: u32,
    x: i32,
    y: i32,
) -> *mut c_void {
    let label = platform::lvx_label_create(parent);
    if label.is_null() {
        return label;
    }
    platform::lvx_label_set_text(label, text);
    if style != 0 {
        platform::lvx_style_apply(label, style, 255, 0);
    }
    finish(label, align, x, y);
    label
}

/// Progress bar used by the memory and storage cards.
pub unsafe fn add_bar(
    parent: *mut c_void,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    value: i32,
) -> *mut c_void {
    let bar = platform::lv_bar_create(parent);
    if bar.is_null() {
        return bar;
    }
    platform::lvx_object_set_size(bar, w, h);
    platform::lv_bar_set_range(bar, 0, 100);
    platform::lv_bar_set_value(bar, value, 0);
    finish(bar, platform::LV_ALIGN_TOP_LEFT, x, y);
    bar
}

pub fn style_body() -> usize {
    SYMBOLS.style_misans_medium_24
}

pub fn style_title() -> usize {
    SYMBOLS.style_misans_medium_28
}

// ---- clock --------------------------------------------------------------

#[repr(C)]
struct Timespec {
    tv_sec: i64,
    tv_nsec: i32,
}

type ClockGettimeFn = unsafe extern "C" fn(clock_id: u32, ts: *mut Timespec) -> i32;

const CLOCK_REALTIME: u32 = 0;
/// China-market wearable: the system does not expose a timezone to modules, so
/// the offset is a constant until a settings module owns it in a later phase.
const TZ_OFFSET_SECS: i64 = 8 * 3600;

/// Write "HH:MM\0" into `out` (needs 6 bytes). Returns false when the clock is
/// unavailable, leaving the buffer untouched.
pub fn format_clock(out: &mut [u8; 6]) -> bool {
    let mut ts = Timespec { tv_sec: 0, tv_nsec: 0 };
    let f: ClockGettimeFn = unsafe { core::mem::transmute(SYMBOLS.nuttx_clock_gettime) };
    let rc = unsafe { f(CLOCK_REALTIME, &mut ts) };
    if rc != 0 || ts.tv_sec <= 0 {
        return false;
    }
    let local = (ts.tv_sec + TZ_OFFSET_SECS) as u32;
    // 32-bit arithmetic on purpose: a 64-bit modulo would drag in
    // __aeabi_ldivmod, which a no_std module cannot rely on here. Seconds since
    // the epoch fit in u32 until 2106.
    let secs_of_day = local % 86_400;
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    out[0] = b'0' + (hour / 10) as u8;
    out[1] = b'0' + (hour % 10) as u8;
    out[2] = b':';
    out[3] = b'0' + (minute / 10) as u8;
    out[4] = b'0' + (minute % 10) as u8;
    out[5] = 0;
    true
}
