//! Run the production image helper with a recording firmware boundary.
//! rustc --edition=2021 --test tests/ui_images.rs -o /tmp/chaos-image-tests
#![allow(dead_code)]

use core::ffi::c_void;
use std::sync::Mutex;

#[path = "../core/src/ui.rs"]
mod ui;
#[path = "../core/src/generated_symbols.rs"]
mod generated_symbols;

static CALLS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
static TEST_LOCK: Mutex<()> = Mutex::new(());
const SOURCE: &[u8] = concat!(env!("CHAOS_ASSET_DIR"), "/home_header.bin\0").as_bytes();

mod platform {
    use super::*;
    pub const LV_ALIGN_TOP_LEFT: u32 = 1;
    pub const LV_OBJ_FLAG_SCROLLABLE: u32 = 16;
    pub const LV_OBJ_FLAG_CLICKABLE: u32 = 2;
    pub const LV_OBJ_FLAG_EVENT_BUBBLE: u32 = 0x4000;
    pub unsafe fn lv_image_create(parent: *mut c_void) -> *mut c_void {
        CALLS.lock().unwrap().push("create");
        parent
    }
    pub unsafe fn lv_image_set_src(image: *mut c_void, source: *const c_void) {
        assert!(!image.is_null());
        assert_eq!(source, SOURCE.as_ptr().cast::<c_void>());
        CALLS.lock().unwrap().push("set_src");
    }
    pub unsafe fn lv_obj_clear_flag(image: *mut c_void, flag: u32) {
        assert!(!image.is_null());
        assert_eq!(flag, LV_OBJ_FLAG_SCROLLABLE);
        CALLS.lock().unwrap().push("clear_scroll");
    }
    pub unsafe fn lvx_object_align(image: *mut c_void, align: u32, x: i32, y: i32) {
        assert!(!image.is_null());
        assert_eq!((align, x, y), (LV_ALIGN_TOP_LEFT, 0, 80));
        CALLS.lock().unwrap().push("align");
    }
    pub unsafe fn lvx_label_create(parent: *mut c_void) -> *mut c_void { parent }
    pub unsafe fn lvx_label_set_text(_: *mut c_void, text: *const u8) { assert!(!text.is_null()); }
    pub unsafe fn lvx_style_apply(_: *mut c_void, style: usize, opacity: u8, selector: u32) -> i32 {
        assert_ne!(style, 0);
        assert_eq!((opacity, selector), (255, 0));
        CALLS.lock().unwrap().push("visible_text");
        0
    }
    pub unsafe fn lv_bar_create(_: *mut c_void) -> *mut c_void { unreachable!() }
    pub unsafe fn lvx_object_set_size(_: *mut c_void, _: i32, _: i32) { unreachable!() }
    pub unsafe fn lv_bar_set_range(_: *mut c_void, _: i32, _: i32) { unreachable!() }
    pub unsafe fn lv_bar_set_value(_: *mut c_void, _: i32, _: u32) { unreachable!() }
    pub unsafe fn lvx_object_add_flag(_: *mut c_void, _: u32) { unreachable!() }
    pub unsafe fn lv_obj_add_event_cb(_: *mut c_void, _: *const c_void, _: u32, _: *mut c_void) { unreachable!() }
    pub unsafe fn lv_obj_set_style_bg_opa(_: *mut c_void, _: u8, _: u32) { unreachable!() }
    pub unsafe fn lv_obj_set_style_bg_color(_: *mut c_void, _: u32, _: u32) { unreachable!() }
    pub unsafe fn lv_obj_set_style_radius(_: *mut c_void, _: i32, _: u32) { unreachable!() }
    pub unsafe fn lv_event_get_code(_: *mut c_void) -> u32 { unreachable!() }
    pub unsafe fn activity_page_back() { unreachable!() }
    pub unsafe fn realtime_seconds() -> Option<i64> { Some(91680) }
}

#[test]
fn image_gets_a_source_only_after_successful_creation() {
    let _guard = TEST_LOCK.lock().unwrap();
    CALLS.lock().unwrap().clear();
    unsafe {
        assert!(ui::add_image(core::ptr::null_mut(), SOURCE, 0, 80).is_null());
        assert_eq!(*CALLS.lock().unwrap(), ["create"]);
        CALLS.lock().unwrap().clear();

        let parent = core::ptr::dangling_mut();
        assert_eq!(ui::add_image(parent, SOURCE, 0, 80), parent);
        assert_eq!(*CALLS.lock().unwrap(), ["create", "set_src", "clear_scroll", "align"]);
    }
}

#[test]
fn runtime_text_is_visible_after_applying_font_style() {
    let _guard = TEST_LOCK.lock().unwrap();
    CALLS.lock().unwrap().clear();
    unsafe {
        ui::add_label(core::ptr::dangling_mut(), b"09:28\0".as_ptr(), ui::style_body(), 1, 0, 80);
    }
    assert_eq!(*CALLS.lock().unwrap(), ["visible_text", "align"]);
}
