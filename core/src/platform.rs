//! Firmware-specific symbol call wrappers for p67-3.101.043.

use core::ffi::c_void;
use crate::generated_symbols::*;

pub type AppInstallFn = unsafe extern "C" fn(
    app_desc: *const c_void,
    pages: *const *const c_void,
    page_count: u32,
) -> i32;

pub type AppLauncherAddFn = unsafe extern "C" fn(app_id: u16) -> i32;

pub type LvObjAddEventCbFn = unsafe extern "C" fn(
    obj: *mut c_void,
    cb: *const c_void,
    filter: u32,
    user_data: *mut c_void,
);

pub type LvObjClearFlagFn = unsafe extern "C" fn(obj: *mut c_void, flag: u32);
pub type LvObjSetStyleBgOpaFn = unsafe extern "C" fn(obj: *mut c_void, value: u8, selector: u32);

#[inline(always)]
pub unsafe fn app_install(
    app_desc: *const c_void,
    pages: *const *const c_void,
    page_count: u32,
) -> i32 {
    let f: AppInstallFn = core::mem::transmute(ADDR_APP_INSTALL);
    f(app_desc, pages, page_count)
}

#[inline(always)]
pub unsafe fn app_launcher_add(app_id: u16) -> i32 {
    let f: AppLauncherAddFn = core::mem::transmute(ADDR_APP_LAUNCHER_ADD);
    f(app_id)
}

#[inline(always)]
pub unsafe fn lv_obj_add_event_cb(
    obj: *mut c_void,
    cb: *const c_void,
    filter: u32,
    user_data: *mut c_void,
) {
    let f: LvObjAddEventCbFn = core::mem::transmute(ADDR_LV_OBJ_ADD_EVENT_CB);
    f(obj, cb, filter, user_data);
}

#[inline(always)]
pub unsafe fn lv_obj_clear_flag(obj: *mut c_void, flag: u32) {
    let f: LvObjClearFlagFn = core::mem::transmute(ADDR_LV_OBJ_CLEAR_FLAG);
    f(obj, flag);
}

#[inline(always)]
pub unsafe fn lv_obj_set_style_bg_opa(obj: *mut c_void, value: u8, selector: u32) {
    let f: LvObjSetStyleBgOpaFn = core::mem::transmute(ADDR_LV_OBJ_SET_STYLE_BG_OPA);
    f(obj, value, selector);
}
