//! Host page composition and owner-scoped refresh. Sampling belongs to the
//! resource submodule; active header/readout components belong to chaos-ui.
use core::ffi::c_void;
use core::ptr;
use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
use crate::{components, metrics, platform, ui};
use chaos_ui::{CardReadout, ReadoutSpec};

static CLOCK_LABEL: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static CLOCK_TIMER: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static CLOCK_VALUE: AtomicU32 = AtomicU32::new(u32::MAX);
static CPU_LABEL: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static MEM_LABEL: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static STORAGE_LABEL: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static MEM_BAR: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static STORAGE_BAR: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static METRICS_TIMER: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
const NO_DATA: &[u8] = b"--\0";

fn has_metrics_widgets() -> bool {
    [&CPU_LABEL, &MEM_LABEL, &STORAGE_LABEL, &MEM_BAR, &STORAGE_BAR]
        .iter().any(|slot| !slot.load(Ordering::Acquire).is_null())
}

unsafe extern "C" fn clock_tick(_timer: *mut c_void) {
    let label = CLOCK_LABEL.load(Ordering::Acquire);
    if label.is_null() { return; }
    let mut text = *b"--:--\0";
    ui::format_clock(&mut text);
    let value = u32::from_le_bytes([text[0], text[1], text[3], text[4]]);
    if CLOCK_VALUE.swap(value, Ordering::AcqRel) != value {
        platform::lvx_label_set_text(label, text.as_ptr());
    }
}

unsafe extern "C" fn metrics_tick(_timer: *mut c_void) {
    if !has_metrics_widgets() { return; }
    chaos_module_resource_monitor::chaos_module_tick();
    let snap = metrics::snapshot();
    let backend = ui::overlay_backend();
    let mut cpu_text = [0;8];
    let text = snap.cpu_tenths.and_then(|n| metrics::format_percent(&mut cpu_text,n)).unwrap_or(NO_DATA);
    chaos_ui::update_readout(&backend, CardReadout {
        value: CPU_LABEL.load(Ordering::Acquire), progress: ptr::null_mut(),
    }, text, None);
    for (value, bar, usage) in [
        (&MEM_LABEL, &MEM_BAR, snap.memory_kib),
        (&STORAGE_LABEL, &STORAGE_BAR, snap.storage_kib),
    ] {
        let mut buffer = [0;24];
        let (text, percent) = match usage {
            Some((used,total)) => (metrics::format_usage(&mut buffer,used,total), chaos_ui::usage_percent(used,total)),
            None => (NO_DATA,None),
        };
        chaos_ui::update_readout(&backend, CardReadout {
            value: value.load(Ordering::Acquire), progress: bar.load(Ordering::Acquire),
        }, text, percent);
    }
}

/// UI owner thread; root and its children are owned by the page runtime.
pub unsafe fn mount(root: *mut c_void) {
    if root.is_null() { return; }
    ui::add_image(root, ui::ASSET_HEADER, 0, 0);
    let backend = ui::overlay_backend();
    let header = chaos_ui::page_header(&backend, root, ui::back_clicked);
    (backend.hit_create)(root,258,6,72,72,crate::core_pages::open_settings);
    CLOCK_LABEL.store(header.clock, Ordering::Release);
    CLOCK_VALUE.store(u32::MAX, Ordering::Release);
    let list = platform::lvx_page_content_create(root);
    if !list.is_null() {
        platform::lvx_object_set_size(list, ui::SCREEN_W, ui::CONTENT_H);
        platform::lvx_object_align(list, platform::LV_ALIGN_TOP_LEFT, 0, ui::HEADER_H);
        platform::lv_obj_set_scroll_dir(list, platform::LV_DIR_VER);
        platform::lv_obj_set_scrollbar_mode(list, platform::LV_SCROLLBAR_MODE_OFF);
        ui::add_image(list, ui::ASSET_CONTENT, 0, 0);
        // Figma+EX: value is 20px from the card's left, 61px from its top;
        // frame x=7, card tops=92/216/353, content starts at y=80.
        let cpu = chaos_ui::card_readout(&backend, list, ReadoutSpec { x:27, y:73, progress:None });
        CPU_LABEL.store(cpu.value, Ordering::Release);
        let memory = chaos_ui::card_readout(&backend, list, ReadoutSpec { x:27, y:197,
            progress:Some((27,239,284,13)) });
        MEM_LABEL.store(memory.value, Ordering::Release);
        MEM_BAR.store(memory.progress, Ordering::Release);
        let storage = chaos_ui::card_readout(&backend, list, ReadoutSpec { x:27, y:334,
            progress:Some((27,376,284,13)) });
        STORAGE_LABEL.store(storage.value, Ordering::Release);
        STORAGE_BAR.store(storage.progress, Ordering::Release);
        // Figma 2:230 / 2:168: y493 title, y543 first card in frame space.
        // These objects extend the existing scroller below the statistics.
        let cards = components::backend();
        chaos_ui::label(&cards, list, chaos_ui::LabelSpec {text:"工具\0".as_bytes(),
            size:32, color:chaos_ui::THEME.text, x:20, y:413, centered:false});
        chaos_ui::action_card(&cards, list, 463, "更多\0".as_bytes(),
            Some(crate::core_pages::open_settings));
        // Entry requested ahead of the independent FileManagement module.
        chaos_ui::action_card(&cards, list, 577, "文件管理\0".as_bytes(), None);
        // Preserve the design's 20px trailing space when the list reaches its end.
        let footer = chaos_ui::label(&cards, list, chaos_ui::LabelSpec {text:b"\0",
            size:32, color:chaos_ui::THEME.text, x:0, y:683, centered:false});
        if !footer.is_null() { (cards.object_set_size)(footer,1,20); }
    }
    resume();
}

/// Re-entering/waking reuses a surviving tree and starts at most one timer per
/// source. Immediate refresh prevents the old value surviving until a tick.
pub unsafe fn resume() {
    if !CLOCK_LABEL.load(Ordering::Acquire).is_null() {
        if CLOCK_TIMER.load(Ordering::Acquire).is_null() {
            CLOCK_TIMER.store(platform::lv_timer_create(clock_tick, 1_000, ptr::null_mut()), Ordering::Release);
        }
        clock_tick(ptr::null_mut());
    }
    if has_metrics_widgets() {
        if METRICS_TIMER.load(Ordering::Acquire).is_null() {
            METRICS_TIMER.store(platform::lv_timer_create(metrics_tick, 1_000, ptr::null_mut()), Ordering::Release);
        }
        metrics_tick(ptr::null_mut());
    }
}

/// Background/screen-off stops sampling but retains the still-owned objects.
pub unsafe fn pause() {
    for slot in [&CLOCK_TIMER, &METRICS_TIMER] {
        let timer = slot.swap(ptr::null_mut(), Ordering::AcqRel);
        if !timer.is_null() { platform::lv_timer_del(timer); }
    }
}

/// Must run before the firmware recursively deletes the root tree.
pub unsafe fn unmount() {
    pause();
    for slot in [&CLOCK_LABEL, &CPU_LABEL, &MEM_LABEL, &STORAGE_LABEL, &MEM_BAR, &STORAGE_BAR] {
        slot.store(ptr::null_mut(), Ordering::Release);
    }
    CLOCK_VALUE.store(u32::MAX, Ordering::Release);
}
