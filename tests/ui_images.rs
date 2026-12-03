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
const SOURCE: &[u8] = b"/data/chaos/assets/home_header.bin\0";

mod platform {
    use super::*;
    pub const LV_ALIGN_TOP_LEFT: u32 = 1;
    pub const LV_OBJ_FLAG_SCROLLABLE: u32 = 16;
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
    pub unsafe fn lvx_label_create(_: *mut c_void) -> *mut c_void { unreachable!() }
    pub unsafe fn lvx_label_set_text(_: *mut c_void, _: *const u8) { unreachable!() }
    pub unsafe fn lvx_style_apply(_: *mut c_void, _: usize, _: u32, _: u32) -> i32 { unreachable!() }
    pub unsafe fn lv_bar_create(_: *mut c_void) -> *mut c_void { unreachable!() }
    pub unsafe fn lvx_object_set_size(_: *mut c_void, _: i32, _: i32) { unreachable!() }
    pub unsafe fn lv_bar_set_range(_: *mut c_void, _: i32, _: i32) { unreachable!() }
    pub unsafe fn lv_bar_set_value(_: *mut c_void, _: i32, _: u32) { unreachable!() }
}

#[test]
fn image_gets_a_source_only_after_successful_creation() {
    unsafe {
        assert!(ui::add_image(core::ptr::null_mut(), SOURCE, 0, 80).is_null());
        assert_eq!(*CALLS.lock().unwrap(), ["create"]);
        CALLS.lock().unwrap().clear();

        let parent = core::ptr::dangling_mut();
        assert_eq!(ui::add_image(parent, SOURCE, 0, 80), parent);
        assert_eq!(*CALLS.lock().unwrap(), ["create", "set_src", "clear_scroll", "align"]);
    }
}
