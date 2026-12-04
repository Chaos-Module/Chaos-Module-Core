//! Host tests for production hook preflight and retry decisions. No firmware
//! address is dereferenced and no stock callback is executed on the host.
//! rustc --edition=2021 --test tests/settings_entry.rs -o /tmp/chaos-settings-tests
#![allow(dead_code)]
use core::ffi::c_void;

#[path = "../core/src/settings_entry.rs"]
mod settings_entry;
#[path = "../core/src/generated_symbols.rs"]
mod generated_symbols;

mod app {
    pub fn app_id() -> u16 { unreachable!() }
    pub fn registered() -> bool { unreachable!() }
}
mod metrics {
    pub unsafe fn chaos_fs_read(_: *const u8, _: *mut u8, _: u32) -> i32 { unreachable!() }
    pub unsafe fn fs_write_file(_: *const u8, _: &[u8]) -> bool { true }
}
mod platform {
    use super::*;
    pub unsafe fn lv_event_get_code(_: *mut c_void) -> u32 { unreachable!() }
    pub unsafe fn activity_page_goto(_: u32, _: u32, _: u32, _: u32) -> i32 { unreachable!() }
    pub unsafe fn lv_obj_add_event_cb(_: *mut c_void, _: *const c_void, _: u32, _: *mut c_void) {
        unreachable!()
    }
}
