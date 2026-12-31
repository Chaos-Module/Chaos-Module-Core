//! Presentation primitives shared by Chaos pages.
//!
//! Pages are built from design-exported images plus a small number of runtime
//! labels, so this module only needs to create images, labels, bars and clock
//! text — not a general widget toolkit.

#![allow(dead_code)]

use core::ffi::c_void;

#[cfg(not(any(chaos_lvgl8, chaos_p65)))]
use crate::generated_symbols::*;
use crate::platform;

pub const SCREEN_W: i32 = chaos_ui::THEME.screen_w;
pub const SCREEN_H: i32 = chaos_ui::THEME.screen_h;
/// Fixed header band, matching the design frame's title area.
pub const HEADER_H: i32 = chaos_ui::THEME.header_h;
/// Scrollable region below the header.
pub const CONTENT_H: i32 = SCREEN_H - HEADER_H;

pub const ASSET_HEADER: &[u8] = concat!(env!("CHAOS_ASSET_DIR"), "/home_header.bin\0").as_bytes();
pub const ASSET_CONTENT: &[u8] = concat!(env!("CHAOS_ASSET_DIR"), "/home_content.bin\0").as_bytes();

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
#[cfg(not(chaos_p65))]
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
    #[cfg(any(chaos_lvgl8, chaos_p65))] { 24 }
    #[cfg(not(any(chaos_lvgl8, chaos_p65)))] { SYMBOLS.style_misans_medium_24 }
}

pub fn style_title() -> usize {
    #[cfg(any(chaos_lvgl8, chaos_p65))] { 28 }
    #[cfg(not(any(chaos_lvgl8, chaos_p65)))] { SYMBOLS.style_misans_medium_28 }
}

// ---- clock --------------------------------------------------------------

/// China-market wearable: the system does not expose a timezone to modules, so
/// the offset is a constant until a settings module owns it in a later phase.
const TZ_OFFSET_SECS: i64 = 8 * 3600;

/// One cache per header, reset on every remount, even if LVGL reused a
/// label address. Only the UI owner paints; timer cadence stays unchanged.
pub(crate) struct ClockPaint(core::sync::atomic::AtomicU32);
impl ClockPaint {
    pub(crate) const fn new() -> Self {
        Self(core::sync::atomic::AtomicU32::new(0))
    }

    pub(crate) fn reset(&self) {
        self.0.store(0, core::sync::atomic::Ordering::Relaxed);
    }

    pub(crate) unsafe fn refresh(&self, label: *mut c_void) {
        use core::sync::atomic::Ordering::Relaxed;
        if label.is_null() { return; }
        let mut text = *b"--:--\0";
        format_clock(&mut text);
        let digits = u32::from_le_bytes([text[0], text[1], text[3], text[4]]);
        if self.0.load(Relaxed) != digits {
            self.0.store(digits, Relaxed);
            platform::lvx_label_set_text(label, text.as_ptr());
        }
    }
}

/// Write "HH:MM\0" into `out` (needs 6 bytes). Returns false when the clock is
/// unavailable, leaving the buffer untouched.
pub fn format_clock(out: &mut [u8; 6]) -> bool {
    let Some(seconds) = (unsafe { platform::realtime_seconds() }) else { return false; };
    let local = (seconds + TZ_OFFSET_SECS) as u32;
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


unsafe extern "C" fn overlay_text(parent: *mut c_void, text: *const u8, size: i32,
    opacity: u8, align: u32, x: i32, y: i32) -> *mut c_void {
    let label = platform::lvx_label_create(parent);
    if !label.is_null() {
        let style = if size == 24 { style_body() } else { style_title() };
        platform::lvx_style_apply(label, style, opacity, 0);
        platform::lvx_label_set_text(label, text);
        platform::lv_obj_clear_flag(label, platform::LV_OBJ_FLAG_CLICKABLE | platform::LV_OBJ_FLAG_SCROLLABLE);
        platform::lvx_object_align(label, align, x, y);
    }
    label
}

unsafe extern "C" fn overlay_text_set(label: *mut c_void, text: *const u8) {
    platform::lvx_label_set_text(label, text);
}

unsafe extern "C" fn overlay_hit(parent: *mut c_void, x: i32, y: i32, w: i32, h: i32,
    callback: unsafe extern "C" fn(*mut c_void)) -> *mut c_void {
    // An empty label has no container border/theme padding. Its fixed object
    // bounds are the real hit target above the design's Back_B image.
    let hit = platform::lvx_label_create(parent);
    if !hit.is_null() {
        platform::lvx_label_set_text(hit, b"\0".as_ptr());
        platform::lv_obj_set_style_bg_opa(hit, 0, 0);
        platform::lvx_object_set_size(hit, w, h);
        platform::lvx_object_align(hit, platform::LV_ALIGN_TOP_LEFT, x, y);
        platform::lv_obj_clear_flag(hit, platform::LV_OBJ_FLAG_SCROLLABLE | platform::LV_OBJ_FLAG_EVENT_BUBBLE);
        platform::lvx_object_add_flag(hit, platform::LV_OBJ_FLAG_CLICKABLE);
        platform::lv_obj_add_event_cb(hit, callback as *const () as *const c_void, 7, core::ptr::null_mut());
        #[cfg(chaos_target_generated)]
        {
            platform::lv_obj_set_style_radius(hit, w.min(h) / 2, 0);
            crate::motion::bind_overlay_press(hit, parent);
        }
    }
    hit
}

#[cfg(chaos_p65)]
unsafe extern "C" fn overlay_progress(parent: *mut c_void, x: i32, y: i32, w: i32, h: i32) -> *mut c_void {
    if w != chaos_ui::THEME.card_w - 40 || h != 13 { return core::ptr::null_mut(); }
    chaos_ui::watch_readout_progress(&crate::components::backend(), parent, x, y)
}

#[cfg(not(chaos_p65))]
unsafe extern "C" fn overlay_progress(parent: *mut c_void, x: i32, y: i32, w: i32, h: i32) -> *mut c_void {
    let bar = platform::lv_bar_create(parent);
    if !bar.is_null() {
        #[cfg(chaos_target_generated)]
        crate::motion::register(bar, parent);
        platform::lvx_object_set_size(bar, w, h);
        platform::lv_bar_set_range(bar, 0, 100);
        platform::lv_obj_clear_flag(bar, platform::LV_OBJ_FLAG_CLICKABLE | platform::LV_OBJ_FLAG_SCROLLABLE);
        for selector in [0, 0x20000] {
            platform::lv_obj_set_style_bg_opa(bar, 255, selector);
            platform::lv_obj_set_style_radius(bar, h / 2, selector);
        }
        platform::lv_obj_set_style_bg_color(bar, chaos_ui::THEME.surface_alt, 0);
        platform::lv_obj_set_style_bg_color(bar, 0xD9D9D9, 0x20000);
        platform::lvx_object_align(bar, platform::LV_ALIGN_TOP_LEFT, x, y);
    }
    bar
}

unsafe extern "C" fn overlay_progress_set(bar: *mut c_void, percent: u32) {
    let percent = percent.min(100) as i32;
    #[cfg(chaos_target_generated)]
    {
        use chaos_ui::motion::{ONE, Preset};
        crate::motion::value_to(bar, 0, percent * ONE, Preset::Layout, draw_progress);
    }
    #[cfg(not(chaos_target_generated))]
    platform::lv_bar_set_value(bar, percent, 0);
}

#[cfg(chaos_target_generated)]
unsafe fn draw_progress(bar: *mut c_void, value: i32) {
    use chaos_ui::motion::ONE;
    let percent = ((value + ONE / 2) / ONE).clamp(0, 100);
    #[cfg(chaos_p65)]
    chaos_ui::watch_readout_set(&crate::components::backend(), bar, percent as u32);
    #[cfg(not(chaos_p65))]
    platform::lv_bar_set_value(bar, percent, 0);
}

pub const fn overlay_backend() -> chaos_ui::OverlayBackend {
    chaos_ui::OverlayBackend { text_create: overlay_text, text_set: overlay_text_set,
        hit_create: overlay_hit, progress_create: overlay_progress, progress_set: overlay_progress_set }
}

pub unsafe extern "C" fn back_clicked(event: *mut c_void) {
    #[cfg(all(feature = "cube-intake", chaos_target_generated))]
    if crate::core_pages::clicked(event) { crate::core_pages::back(); }
    #[cfg(not(all(feature = "cube-intake", chaos_target_generated)))]
    if !event.is_null() && platform::lv_event_get_code(event) == 7 { platform::activity_page_back(); }
}
