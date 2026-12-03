//! Chaos homepage: header band, scrolling card list, live readouts.
//!
//! The visual comes from two design-derived images (header 336x80, content
//! 336x817). Everything you see — background, card shapes, radii, card titles,
//! section labels — is those images. This module only adds the pieces that
//! change at runtime, at the exact coordinates the build pipeline flattened:
//!
//!   CPU value      x 28   y  82
//!   Memory value   x 28   y 205
//!   Storage value  x 28   y 342
//!
//! The numbers come from the resource-monitor module through the metrics
//! registry. When the module has nothing usable to say, the readout stays "--".

use core::ffi::c_void;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::metrics;
use crate::platform;
use crate::ui;

static CLOCK_LABEL: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static CLOCK_TIMER: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static CPU_LABEL: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static MEM_LABEL: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static METRICS_TIMER: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

const CLOCK_TEXT: &[u8] = b"00:00\0";

/// Shown when a module has not published a usable sample yet. Two dashes read
/// as "not wired up"; a fabricated number would read as a measurement.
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

unsafe extern "C" fn metrics_tick(_timer: *mut c_void) {
    // Drive the module, then render whatever it published.
    chaos_module_resource_monitor::chaos_module_tick();
    let snap = metrics::snapshot();

    let cpu = CPU_LABEL.load(Ordering::Acquire);
    if !cpu.is_null() {
        let mut buf = [0u8; 8];
        match snap.cpu_pct.and_then(|p| metrics::format_percent(&mut buf, p)) {
            Some(text) => platform::lvx_label_set_text(cpu, text.as_ptr()),
            None => platform::lvx_label_set_text(cpu, NO_DATA.as_ptr()),
        }
    }

    let mem = MEM_LABEL.load(Ordering::Acquire);
    if !mem.is_null() {
        match (snap.mem_used_mb, snap.mem_total_mb) {
            (Some(used), Some(total)) => {
                let mut buf = [0u8; 24];
                let text = metrics::format_usage(&mut buf, used, total);
                platform::lvx_label_set_text(mem, text.as_ptr());
            }
            _ => platform::lvx_label_set_text(mem, NO_DATA.as_ptr()),
        }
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

        let cpu = ui::add_label(
            list, NO_DATA.as_ptr(), ui::style_body(), platform::LV_ALIGN_TOP_LEFT, 28, 82,
        );
        CPU_LABEL.store(cpu, Ordering::Release);

        let mem = ui::add_label(
            list, NO_DATA.as_ptr(), ui::style_body(), platform::LV_ALIGN_TOP_LEFT, 28, 205,
        );
        MEM_LABEL.store(mem, Ordering::Release);

        // Storage has no provider yet: the design's track stays as drawn and the
        // readout stays "--" rather than claiming a usage figure.
        ui::add_label(
            list, NO_DATA.as_ptr(), ui::style_body(), platform::LV_ALIGN_TOP_LEFT, 28, 342,
        );
    }

    // --- clocks and sampling ---
    let timer = platform::lv_timer_create(clock_tick, 15_000, ptr::null_mut());
    CLOCK_TIMER.store(timer, Ordering::Release);
    clock_tick(ptr::null_mut());

    let m_timer = platform::lv_timer_create(metrics_tick, 2_000, ptr::null_mut());
    METRICS_TIMER.store(m_timer, Ordering::Release);
    // First pass has no previous sample, so the CPU readout deliberately shows
    // "--" until the second tick two seconds later.
    metrics_tick(ptr::null_mut());
}

/// Release everything mount() created that the page framework does not own.
///
/// # Safety
/// Must be called from `on_ui_destroy`, before the runtime deletes the root.
pub unsafe fn unmount() {
    for slot in [&CLOCK_TIMER, &METRICS_TIMER] {
        let timer = slot.swap(ptr::null_mut(), Ordering::AcqRel);
        if !timer.is_null() {
            platform::lv_timer_del(timer);
        }
    }
    // Labels and images belong to the root tree, which the runtime deletes.
    for slot in [&CLOCK_LABEL, &CPU_LABEL, &MEM_LABEL] {
        slot.store(ptr::null_mut(), Ordering::Release);
    }
}
