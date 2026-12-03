//! Chaos homepage: header band, scrolling card list, live readouts.
//!
//! The visual comes from two design-derived images (header 336x80, content
//! 336x817). Everything you see — background, card shapes, radii, card titles,
//! section labels — is those images. This module only adds the pieces that
//! change at runtime, at the exact coordinates the build pipeline flattened:
//!
//!   CPU value      x 28   y  82     Memory value   x 28   y 205
//!   Memory bar     x 26   y 239    Storage value  x 28   y 342
//!   Storage bar    x 26   y 376
//!
//! Values are placeholders until the device-information module exists; showing
//! invented numbers would be worse than showing none.

use core::ffi::c_void;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::platform;
use crate::ui;

static CLOCK_LABEL: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static CLOCK_TIMER: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

const CLOCK_TEXT: &[u8] = b"00:00\0";

/// Placeholder for readouts that no module provides yet. Rendered as two dashes
/// so it reads as "not wired up", never as a fake measurement.
const NO_DATA: &[u8] = b"--\0";

unsafe extern "C" fn clock_tick(_timer: *mut c_void) {
    let label = CLOCK_LABEL.load(Ordering::Acquire);
    if label.is_null() {
        return;
    }
    // `lvx_label_set_text` copies the string into the label, so a stack buffer
    // is safe here and avoids yet another static.
    let mut buf = [0u8; 6];
    if ui::format_clock(&mut buf) {
        platform::lvx_label_set_text(label, buf.as_ptr());
    }
}

/// Build the homepage inside the runtime-provided root object.
///
/// # Safety
/// `root` must be the live LVGL root the page framework passed to `on_create`,
/// and this must run on the UI owner thread.
pub unsafe fn mount(root: *mut c_void) {
    if root.is_null() {
        return;
    }

    // --- fixed header ---
    ui::add_image(root, ui::ASSET_HEADER, 0, 0);

    let clock = ui::add_label(
        root,
        CLOCK_TEXT.as_ptr(),
        ui::style_title(),
        platform::LV_ALIGN_TOP_MID,
        0,
        6,
    );
    CLOCK_LABEL.store(clock, Ordering::Release);

    // --- scrolling card list ---
    let list = platform::lvx_page_content_create(root);
    if !list.is_null() {
        platform::lvx_object_set_size(list, ui::SCREEN_W, ui::CONTENT_H);
        platform::lvx_object_align(list, platform::LV_ALIGN_TOP_LEFT, 0, ui::HEADER_H);
        platform::lv_obj_set_scroll_dir(list, platform::LV_DIR_VER);
        platform::lv_obj_set_scrollbar_mode(list, platform::LV_SCROLLBAR_MODE_OFF);

        ui::add_image(list, ui::ASSET_CONTENT, 0, 0);

        ui::add_label(
            list,
            NO_DATA.as_ptr(),
            ui::style_body(),
            platform::LV_ALIGN_TOP_LEFT,
            28,
            82,
        );
        ui::add_label(
            list,
            NO_DATA.as_ptr(),
            ui::style_body(),
            platform::LV_ALIGN_TOP_LEFT,
            28,
            205,
        );
        // The bar tracks stay as the design drew them: static rules under the
        // readouts. They get a live fill once a device-information module can
        // supply one; drawing an empty GL bar here would replace a matching
        // design element with a mismatched one.
        ui::add_label(
            list,
            NO_DATA.as_ptr(),
            ui::style_body(),
            platform::LV_ALIGN_TOP_LEFT,
            28,
            342,
        );
    }

    // --- clock ---
    let timer = platform::lv_timer_create(clock_tick, 15_000, ptr::null_mut());
    CLOCK_TIMER.store(timer, Ordering::Release);
    clock_tick(ptr::null_mut());
}

/// Release everything mount() created that the page framework does not own.
///
/// # Safety
/// Must be called from `on_ui_destroy`, before the runtime deletes the root.
pub unsafe fn unmount() {
    let timer = CLOCK_TIMER.swap(ptr::null_mut(), Ordering::AcqRel);
    if !timer.is_null() {
        platform::lv_timer_del(timer);
    }
    // Labels and images belong to the root tree, which the runtime deletes.
    CLOCK_LABEL.store(ptr::null_mut(), Ordering::Release);
}
