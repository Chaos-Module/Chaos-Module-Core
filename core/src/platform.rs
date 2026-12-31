//! Firmware binding layer for the selected LVGL 9 target.
//!
//! Every address in here comes from `firmwares/<target>/symbols/*.toml`, which
//! is generated from the target's recovered symbol evidence. No address is
//! guessed, and nothing from another model or firmware is reused.

#![allow(dead_code)]

use core::ffi::c_void;

use crate::generated_symbols::*;
#[cfg(all(feature="cube-intake", chaos_log_mask))]
pub(crate) mod log_mask;
#[cfg(all(feature="cube-intake",chaos_surface_services))]
pub(crate) mod p67_display;
#[cfg(all(feature="cube-intake",chaos_surface_services))]
pub(crate) use p67_display as watch_display;
#[cfg(all(feature="cube-intake",chaos_p65))]
#[path = "platform/p65_display.rs"]
pub(crate) mod watch_display;
#[cfg(all(feature="cube-intake", any(chaos_surface_services, chaos_p65)))]
pub(crate) mod framebuffer;
#[cfg(all(feature="cube-intake",any(chaos_surface_services, chaos_p65)))]
pub(crate) mod p67_health;
#[cfg(all(feature="cube-intake", any(chaos_surface_services, chaos_scoped_files)))]
pub(crate) mod p67_storage;
#[cfg(all(feature="cube-intake", any(chaos_application_service, chaos_p65)))]
pub(crate) mod p67_apps;
pub mod identity;
#[cfg(all(feature="cube-intake", chaos_application_service))]
#[path = "platform/n67_l2.rs"]
pub(crate) mod l2;
#[cfg(chaos_p65)]
mod p65_usage;
#[cfg(all(chaos_p65, feature = "cube-intake"))]
mod p65_pty;
#[cfg(chaos_p65)]
pub(crate) unsafe fn read_data_usage(output: *mut u8, len: u32) -> i32 {
    p65_usage::read(SYMBOLS.nuttx_statfs, output, len)
}
mod events;
#[cfg(feature = "cube-intake")]
pub(crate) mod cube_registration;
#[cfg(feature = "cube-intake")]
mod local_device;
#[cfg(any(feature = "p2-probe", feature = "cube-intake"))]
pub(crate) mod native_modules;
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
#[allow(dead_code)]
pub(crate) mod p67_proxy;
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
#[allow(dead_code)]
pub(crate) mod p67_spp;
#[cfg(all(feature = "cube-intake", not(chaos_lvgl8), chaos_target_generated))]
pub(crate) mod p67_local_name;
#[cfg(all(feature = "cube-intake", any(chaos_surface_services, chaos_p65)))]
pub(crate) mod p67_transitions;
#[cfg(all(feature = "cube-intake", chaos_surface_services))]
pub(crate) mod p67_memory;
#[cfg(all(feature = "cube-intake", chaos_p65))]
#[path = "platform/p65_memory.rs"]
pub(crate) mod p67_memory;
#[cfg(any(feature = "p2-probe", feature = "cube-intake"))]
pub(crate) mod directory;

pub fn runtime_model(value:&mut[u8;256])->bool {
    identity::read_model(runtime_property,value)
}

// 4.103.053 calls the class constructors directly. The earlier firmware
// exposes wrappers with an extra initialization-options argument.
#[inline(always)]
unsafe fn create_widget(entry: usize, parent: *mut c_void) -> *mut c_void {
    #[cfg(chaos_p67_v4)]
    {
        let create: LvxCreateFn = core::mem::transmute(entry);
        create(parent)
    }
    #[cfg(not(chaos_p67_v4))]
    {
        let create: unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void =
            core::mem::transmute(entry);
        create(parent, core::ptr::null())
    }
}

pub unsafe fn object_create(parent: *mut c_void) -> *mut c_void {
    create_widget(SYMBOLS.lv_obj_create, parent)
}

pub unsafe fn object_remove_styles(object: *mut c_void) {
    let f: unsafe extern "C" fn(*mut c_void) = core::mem::transmute(SYMBOLS.lv_obj_remove_style_all);
    f(object)
}

pub unsafe fn text_opacity(object: *mut c_void, opacity: u8) {
    let f: unsafe extern "C" fn(*mut c_void, u8, u32) = core::mem::transmute(SYMBOLS.lv_obj_set_style_text_opa);
    f(object,opacity,0)
}

pub unsafe fn text_color(object: *mut c_void, color: u32) {
    let f: unsafe extern "C" fn(*mut c_void,u32,u32) = core::mem::transmute(SYMBOLS.lv_obj_set_style_text_color);
    f(object,color,0)
}

/// Firmware property_get has no capacity argument: never pass a smaller buffer.
pub fn runtime_property(key: &[u8], value: &mut [u8;256]) -> bool {
    if key.last() != Some(&0) || key.len() > 127 { return false; }
    value.fill(0);
    let get: unsafe extern "C" fn(*const u8,*mut u8,*const u8)->i32 =
        unsafe { core::mem::transmute(SYMBOLS.property_get) };
    let n=unsafe { get(key.as_ptr(),value.as_mut_ptr(),b"\0".as_ptr()) };
    n > 0 && n <= 255 && value[n as usize] == 0
        && core::str::from_utf8(&value[..n as usize]).is_ok()
}

#[cfg(chaos_p65)]
pub(crate) fn live_record(p: u32, size: u32) -> bool {
    p & 3 == 0 && p >= SETTINGS_RAM_START
        && p.checked_add(size).is_some_and(|end| end <= SETTINGS_RAM_END)
}

/// UI-owned lists and application records on P67 v4 can reside
/// in internal SRAM or either P67 PSRAM data alias. Exclude code aliases.
#[cfg(chaos_p67_v4)]
pub(crate) fn live_record(p: u32, size: u32) -> bool {
    p & 3 == 0 && p.checked_add(size).is_some_and(|end| {
        (p >= SETTINGS_RAM_START && end <= SETTINGS_RAM_END)
            || (p >= 0x38000000 && end <= 0x3a000000)
            || (p >= 0x3c000000 && end <= 0x3e000000)
    })
}

#[cfg(all(feature = "cube-intake", chaos_application_service))]
pub(crate) fn live_record(p: u32, size: u32) -> bool {
    p & 3 == 0 && p67_memory::ram(p, size)
}

// ---- app registry -------------------------------------------------------

pub type AppInstallFn = unsafe extern "C" fn(
    app_desc: *const c_void,
    pages: *const *const c_void,
    page_count: u32,
);

#[cfg(not(chaos_p67_v4))]
pub type AppLauncherAddFn = unsafe extern "C" fn(app_id: u16) -> i32;
#[cfg(chaos_p67_v4)]
pub type AppLauncherAddFn = unsafe extern "C" fn(app_id: u16);

#[cfg(chaos_p67_v4)]
pub type ActivityPageFinishFn = unsafe extern "C" fn(page_desc: *mut c_void);
#[cfg(not(chaos_p67_v4))]
pub type ActivityPageFinishFn = unsafe extern "C" fn(page_desc: *mut c_void) -> i32;
pub type AppLookupFn = unsafe extern "C" fn(app_id: u32) -> *mut c_void;
#[cfg(chaos_p67_v4)]
pub type ActivityPageGotoFn =
    unsafe extern "C" fn(page_key: u32, start_data: u32, param: u32, callbacks: u32);
#[cfg(not(chaos_p67_v4))]
pub type ActivityPageGotoFn =
    unsafe extern "C" fn(page_key: u32, start_data: u32, param: u32, callbacks: u32) -> i32;
pub type LvEventGetCodeFn = unsafe extern "C" fn(event: *mut c_void) -> u32;

#[inline(always)]
pub unsafe fn app_install(
    app_desc: *const c_void,
    pages: *const *const c_void,
    page_count: u32,
) {
    let f: AppInstallFn = core::mem::transmute(SYMBOLS.app_install);
    f(app_desc, pages, page_count)
}

#[inline(always)]
pub unsafe fn app_launcher_add(app_id: u16) {
    let f: AppLauncherAddFn = core::mem::transmute(SYMBOLS.app_launcher_add);
    f(app_id);
}

#[cfg(not(chaos_p65))]
#[inline(always)]
pub unsafe fn activity_page_finish(page_desc: *mut c_void) {
    let f: ActivityPageFinishFn = core::mem::transmute(SYMBOLS.activity_page_finish);
    f(page_desc);
}

/// The .031 settings dispatcher takes one 44-byte stack request. All
/// current Core routes start a page by key without a payload.
#[cfg(chaos_p65)]
pub unsafe fn activity_page_goto(page_key: u32, start_data: u32, param: u32, callbacks: u32) {
    if start_data | param | callbacks != 0 { return; }
    let mut request = [0u32; 11];
    request[1] = page_key;
    let start: unsafe extern "C" fn(*const u32) = core::mem::transmute(SYMBOLS.activity_page_start);
    start(request.as_ptr());
}

#[cfg(not(chaos_p65))]
#[inline(always)]
pub unsafe fn activity_page_goto(page_key: u32, start_data: u32, param: u32, callbacks: u32) {
    let f: ActivityPageGotoFn = core::mem::transmute(SYMBOLS.activity_page_goto);
    f(page_key, start_data, param, callbacks);
}

pub unsafe fn activity_page_back() {
    let f: unsafe extern "C" fn() = core::mem::transmute(SYMBOLS.activity_page_back);
    f();
}

#[inline(always)]
pub unsafe fn lv_event_get_code(event: *mut c_void) -> u32 {
    let f: LvEventGetCodeFn = core::mem::transmute(SYMBOLS.lv_event_get_code);
    events::received(f(event))
}

/// Resolve an app id to its live registry record. Null means the slot is free.
#[inline(always)]
pub unsafe fn app_lookup(app_id: u32) -> *mut c_void {
    let f: AppLookupFn = core::mem::transmute(SYMBOLS.app_lookup);
    f(app_id)
}

// ---- LVX containers and labels -----------------------------------------

pub type LvxCreateFn = unsafe extern "C" fn(parent: *mut c_void) -> *mut c_void;
pub type LvxLabelSetTextFn = unsafe extern "C" fn(label: *mut c_void, text: *const u8);
pub type LvxSetSizeFn = unsafe extern "C" fn(obj: *mut c_void, w: i32, h: i32);
pub type LvxAlignFn = unsafe extern "C" fn(obj: *mut c_void, align: u32, x: i32, y: i32);
pub type LvxAddFlagFn = unsafe extern "C" fn(obj: *mut c_void, flag: u32);
pub type LvxDeleteFn = unsafe extern "C" fn(obj: *mut c_void);
#[cfg(chaos_p67_v4)]
pub type LvxStyleApplyFn =
    unsafe extern "C" fn(obj: *mut c_void, style: *const c_void, opacity: u8, selector: u32);
#[cfg(not(chaos_p67_v4))]
pub type LvxStyleApplyFn =
    unsafe extern "C" fn(obj: *mut c_void, style: *const c_void, opacity: u8, selector: u32) -> i32;

#[inline(always)]
pub unsafe fn lvx_page_content_create(parent: *mut c_void) -> *mut c_void {
    let f: LvxCreateFn = core::mem::transmute(SYMBOLS.lvx_page_content_create);
    f(parent)
}

#[inline(always)]
pub unsafe fn lvx_label_create(parent: *mut c_void) -> *mut c_void {
    let f: LvxCreateFn = core::mem::transmute(SYMBOLS.lvx_label_create);
    f(parent)
}

#[inline(always)]
pub unsafe fn lvx_label_set_text(label: *mut c_void, text: *const u8) {
    let f: LvxLabelSetTextFn = core::mem::transmute(SYMBOLS.lvx_label_set_text);
    f(label, text)
}

#[inline(always)]
pub unsafe fn lvx_object_set_size(obj: *mut c_void, w: i32, h: i32) {
    let f: LvxSetSizeFn = core::mem::transmute(SYMBOLS.lvx_object_set_size);
    f(obj, w, h)
}

#[inline(always)]
pub unsafe fn lvx_object_align(obj: *mut c_void, align: u32, x: i32, y: i32) {
    let f: LvxAlignFn = core::mem::transmute(SYMBOLS.lvx_object_align);
    f(obj, align, x, y)
}

#[inline(always)]
pub unsafe fn lvx_object_add_flag(obj: *mut c_void, flag: u32) {
    let f: LvxAddFlagFn = core::mem::transmute(SYMBOLS.lvx_object_add_flag);
    f(obj, flag)
}

#[inline(always)]
pub unsafe fn lvx_object_delete(obj: *mut c_void) {
    #[cfg(chaos_target_generated)]
    crate::motion::forget_tree(obj);
    let f: LvxDeleteFn = core::mem::transmute(SYMBOLS.lvx_object_delete);
    f(obj)
}

#[cfg(chaos_p65)]
mod p65_font;
#[cfg(chaos_p65)]
pub unsafe fn lvx_style_apply(obj: *mut c_void, size: usize, opacity: u8, selector: u32) {
    let font = p65_font::get(SYMBOLS.lvx_font_create, size as i32);
    if !font.is_null() {
        let apply: unsafe extern "C" fn(*mut c_void, *const c_void, u32) =
            core::mem::transmute(SYMBOLS.lv_obj_set_style_text_font);
        apply(obj, font, selector);
    }
    text_color(obj, chaos_ui::THEME.text);
    text_opacity(obj, opacity);
}

#[cfg(not(chaos_p65))]
/// Apply one of the firmware's own style objects (MiSans font sizes) to an object.
#[inline(always)]
pub unsafe fn lvx_style_apply(obj: *mut c_void, style: usize, opacity: u8, selector: u32) {
    let f: LvxStyleApplyFn = core::mem::transmute(SYMBOLS.lvx_style_apply);
    f(obj, style as *const c_void, opacity, selector);
}

// ---- images -------------------------------------------------------------

pub type LvImageSetSrcFn = unsafe extern "C" fn(image: *mut c_void, src: *const c_void);

#[inline(always)]
pub unsafe fn lv_image_create(parent: *mut c_void) -> *mut c_void {
    create_widget(SYMBOLS.lv_image_create, parent)
}

#[inline(always)]
pub unsafe fn lv_image_set_src(image: *mut c_void, src: *const c_void) {
    let f: LvImageSetSrcFn = core::mem::transmute(SYMBOLS.lv_image_set_src);
    f(image, src)
}

// ---- bars ---------------------------------------------------------------

pub type LvBarCreateFn = unsafe extern "C" fn(parent: *mut c_void) -> *mut c_void;
pub type LvBarSetRangeFn = unsafe extern "C" fn(bar: *mut c_void, min: i32, max: i32);
pub type LvBarSetValueFn = unsafe extern "C" fn(bar: *mut c_void, value: i32, anim: u32);

#[cfg(not(chaos_p65))]
#[inline(always)]
pub unsafe fn lv_bar_create(parent: *mut c_void) -> *mut c_void {
    let f: LvBarCreateFn = core::mem::transmute(SYMBOLS.lv_bar_create);
    f(parent)
}

#[cfg(not(chaos_p65))]
#[inline(always)]
pub unsafe fn lv_bar_set_range(bar: *mut c_void, min: i32, max: i32) {
    let f: LvBarSetRangeFn = core::mem::transmute(SYMBOLS.lv_bar_set_range);
    f(bar, min, max)
}

#[cfg(not(chaos_p65))]
#[inline(always)]
pub unsafe fn lv_bar_set_value(bar: *mut c_void, value: i32, anim: u32) {
    let f: LvBarSetValueFn = core::mem::transmute(SYMBOLS.lv_bar_set_value);
    f(bar, value, anim)
}

// ---- timers -------------------------------------------------------------

pub type LvTimerCb = unsafe extern "C" fn(timer: *mut c_void);
pub type LvTimerCreateFn =
    unsafe extern "C" fn(cb: LvTimerCb, period: u32, user_data: *mut c_void) -> *mut c_void;
pub type LvTimerDelFn = unsafe extern "C" fn(timer: *mut c_void);

#[inline(always)]
pub unsafe fn lv_timer_create(cb: LvTimerCb, period: u32, user_data: *mut c_void) -> *mut c_void {
    let f: LvTimerCreateFn = core::mem::transmute(SYMBOLS.lv_timer_create);
    f(cb, period, user_data)
}

#[inline(always)]
pub unsafe fn lv_timer_del(timer: *mut c_void) {
    let f: LvTimerDelFn = core::mem::transmute(SYMBOLS.lv_timer_del);
    f(timer)
}

// ---- scrolling ----------------------------------------------------------

pub type LvSetScrollDirFn = unsafe extern "C" fn(obj: *mut c_void, dir: u32);
pub type LvSetScrollbarModeFn = unsafe extern "C" fn(obj: *mut c_void, mode: u32);

pub const LV_DIR_VER: u32 = 0x0C;
pub const LV_SCROLLBAR_MODE_OFF: u32 = 0;

#[inline(always)]
pub unsafe fn lv_obj_set_scroll_dir(obj: *mut c_void, dir: u32) {
    let f: LvSetScrollDirFn = core::mem::transmute(SYMBOLS.lv_obj_set_scroll_dir);
    f(obj, dir)
}

#[inline(always)]
pub unsafe fn lv_obj_set_scrollbar_mode(obj: *mut c_void, mode: u32) {
    let f: LvSetScrollbarModeFn = core::mem::transmute(SYMBOLS.lv_obj_set_scrollbar_mode);
    f(obj, mode)
}

// ---- existing style helpers --------------------------------------------

pub type LvObjAddEventCbFn =
    unsafe extern "C" fn(obj: *mut c_void, cb: *const c_void, code: u32, user_data: *mut c_void) -> *mut c_void;
pub type LvObjClearFlagFn = unsafe extern "C" fn(obj: *mut c_void, flag: u32);

#[inline(always)]
pub unsafe fn lv_obj_add_event_cb(
    obj: *mut c_void,
    cb: *const c_void,
    code: u32,
    user_data: *mut c_void,
) {
    subscribe(obj, cb, code, user_data);
}

pub(crate) unsafe fn subscribe(
    obj: *mut c_void,
    cb: *const c_void,
    code: u32,
    user_data: *mut c_void,
) -> bool {
    let Some(filter) = events::filter(code) else { return false; };
    let f: LvObjAddEventCbFn = core::mem::transmute(SYMBOLS.lv_obj_add_event_cb);
    !f(obj, cb, filter, user_data).is_null()
}
pub type LvObjSetStyleBgOpaFn = unsafe extern "C" fn(obj: *mut c_void, value: u8, selector: u32);

#[inline(always)]
pub unsafe fn lv_obj_clear_flag(obj: *mut c_void, flag: u32) {
    let f: LvObjClearFlagFn = core::mem::transmute(SYMBOLS.lv_obj_clear_flag);
    f(obj, flag);
}

#[inline(always)]
pub unsafe fn lv_obj_set_style_bg_opa(obj: *mut c_void, value: u8, selector: u32) {
    let f: LvObjSetStyleBgOpaFn = core::mem::transmute(SYMBOLS.lv_obj_set_style_bg_opa);
    f(obj, value, selector);
}

pub unsafe fn lv_obj_set_style_bg_color(obj: *mut c_void, color: u32, selector: u32) {
    let f: unsafe extern "C" fn(*mut c_void, u32, u32) = core::mem::transmute(SYMBOLS.lv_obj_set_style_bg_color);
    f(obj, color, selector);
}

pub unsafe fn lv_obj_set_style_radius(obj: *mut c_void, radius: i32, selector: u32) {
    let f: unsafe extern "C" fn(*mut c_void, i32, u32) = core::mem::transmute(SYMBOLS.lv_obj_set_style_radius);
    f(obj, radius, selector);
}

#[repr(C)]
struct Timespec {
    seconds: i64,
    nanoseconds: i32,
}

const CLOCK_REALTIME: u32 = if cfg!(chaos_p67_v4) { 1 } else { 0 };

pub unsafe fn realtime_seconds() -> Option<i64> {
    let f: unsafe extern "C" fn(u32, *mut Timespec) -> i32 = core::mem::transmute(SYMBOLS.nuttx_clock_gettime);
    let mut time = Timespec { seconds: 0, nanoseconds: 0 };
    if f(CLOCK_REALTIME, &mut time) == 0 && time.seconds > 0 { Some(time.seconds) } else { None }
}

/// LVGL input events begin with the originating/current object pointers.
/// Motion subscriptions never enable event bubbling on a clickable surface.
pub unsafe fn motion_event_object(event: *mut c_void) -> *mut c_void {
    if event.is_null() { core::ptr::null_mut() } else { *event.cast::<*mut c_void>() }
}

#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub const LV_EVENT_GESTURE: u32 = 13;

#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub unsafe fn touch_point(_event: *mut c_void) -> Option<(i32, i32)> {
    let active: unsafe extern "C" fn() -> *mut c_void = core::mem::transmute(SYMBOLS.lv_indev_active);
    let input = active();
    if input.is_null() { return None; }
    let get: unsafe extern "C" fn(*mut c_void, *mut i32) = core::mem::transmute(SYMBOLS.lv_indev_get_point);
    let mut point = [-1; 2];
    get(input, point.as_mut_ptr());
    (point[0] >= 0 && point[1] >= 0).then_some((point[0], point[1]))
}

#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub unsafe fn consume_right_gesture(_event: *mut c_void) -> bool {
    let active: unsafe extern "C" fn() -> *mut c_void =
        core::mem::transmute(SYMBOLS.lv_indev_active);
    let direction: unsafe extern "C" fn(*mut c_void) -> u32 =
        core::mem::transmute(SYMBOLS.lv_indev_get_gesture_dir);
    let input = active();
    if input.is_null() || direction(input) != 2 { return false; }
    let wait: unsafe extern "C" fn(*mut c_void) =
        core::mem::transmute(SYMBOLS.lv_indev_wait_release);
    wait(input);
    true
}

/// Read the already bound native clock with its subsecond precision. A clock
/// adjustment is handled by the motion owner as suspension, avoiding replay.
pub unsafe fn motion_milliseconds() -> Option<u32> {
    let call: unsafe extern "C" fn(u32, *mut Timespec) -> i32 =
        core::mem::transmute(SYMBOLS.nuttx_clock_gettime);
    let mut time = Timespec { seconds: 0, nanoseconds: 0 };
    if call(CLOCK_REALTIME, &mut time) != 0 || time.seconds < 0 || !(0..1_000_000_000).contains(&time.nanoseconds) {
        return None;
    }
    Some((time.seconds as u64).wrapping_mul(1_000).wrapping_add(time.nanoseconds as u64 / 1_000_000) as u32)
}

// ---- file access -------------------------------------------------------

pub const O_RDONLY: i32 = FS_O_RDONLY;
pub const O_WRONLY: i32 = FS_O_WRONLY;
pub const O_CREAT: i32 = FS_O_CREAT;
pub const O_TRUNC: i32 = FS_O_TRUNC;

pub type OpenFn = unsafe extern "C" fn(path: *const u8, flags: i32, mode: i32) -> i32;
pub type ReadFn = unsafe extern "C" fn(fd: i32, buf: *mut c_void, len: u32) -> i32;
pub type WriteFn = unsafe extern "C" fn(fd: i32, buf: *const c_void, len: u32) -> i32;
pub type CloseFn = unsafe extern "C" fn(fd: i32) -> i32;

#[inline(always)]
pub unsafe fn fs_open(path: *const u8, flags: i32, mode: i32) -> i32 {
    let f: OpenFn = core::mem::transmute(SYMBOLS.nuttx_open);
    f(path, flags, mode)
}

#[inline(always)]
pub unsafe fn fs_write(fd: i32, buf: *const c_void, len: u32) -> i32 {
    let f: WriteFn = core::mem::transmute(SYMBOLS.nuttx_write);
    f(fd, buf, len)
}

#[inline(always)]
pub unsafe fn fs_read(fd: i32, buf: *mut c_void, len: u32) -> i32 {
    let f: ReadFn = core::mem::transmute(SYMBOLS.nuttx_read);
    f(fd, buf, len)
}

#[inline(always)]
pub unsafe fn fs_close(fd: i32) -> i32 {
    let f: CloseFn = core::mem::transmute(SYMBOLS.nuttx_close);
    f(fd)
}

// ---- LVGL constants used above -----------------------------------------

pub const LV_ALIGN_TOP_LEFT: u32 = 1;
pub const LV_ALIGN_TOP_MID: u32 = 2;
pub const LV_ALIGN_LEFT_MID: u32 = 7;
pub const LV_ALIGN_CENTER: u32 = 9;

pub const LV_OBJ_FLAG_HIDDEN: u32 = 0x0001;
pub const LV_OBJ_FLAG_CLICKABLE: u32 = 0x0002;
pub const LV_OBJ_FLAG_SCROLLABLE: u32 = 0x0010;
pub const LV_OBJ_FLAG_EVENT_BUBBLE: u32 = 0x4000;
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub const LIST_INDICATOR_EVENTS: (u32, u32) = (12, 36); // Scroll, Delete.
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub const LV_OBJ_FLAG_FLOATING: u32 = 0x40000;

#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub unsafe fn list_scroll_bottom(object: *mut c_void) -> i32 {
    let call: unsafe extern "C" fn(*mut c_void) -> i32 =
        core::mem::transmute(SYMBOLS.lv_obj_get_scroll_bottom);
    call(object)
}
#[cfg(feature="cube-intake")]
#[path="platform/file_image.rs"]
pub(crate) mod file_image;

/// Exact-target public LVGL coordinate ABI, no private layout exposed to pages.
pub unsafe fn keyboard_scroll_x(object:*mut c_void)->i32 {
    let call:unsafe extern "C" fn(*mut c_void)->i32=core::mem::transmute(SYMBOLS.lv_obj_get_scroll_x);
    call(object)
}
#[cfg(chaos_target_generated)]
pub unsafe fn list_scroll_y(object: *mut c_void) -> i32 {
    let call: unsafe extern "C" fn(*mut c_void) -> i32 = core::mem::transmute(SYMBOLS.lv_obj_get_scroll_y);
    call(object)
}
#[cfg(chaos_target_generated)]
pub unsafe fn list_scroll_to_y(object: *mut c_void, y: i32) {
    let call: unsafe extern "C" fn(*mut c_void, i32, u32) =
        core::mem::transmute(SYMBOLS.lv_obj_scroll_to_y);
    call(object, y.max(0), 0);
}
pub unsafe fn keyboard_scroll_to_x(object:*mut c_void,x:i32) {
    let call:unsafe extern "C" fn(*mut c_void,i32,u32)=core::mem::transmute(SYMBOLS.lv_obj_scroll_to_x);
    call(object,x,0);
}

#[cfg(feature="cube-intake")]
#[path="platform/calendar.rs"]
pub(crate) mod calendar;

#[cfg(feature="cube-intake")]
#[path="platform/rotation.rs"]
pub(crate) mod rotation;

#[cfg(feature="cube-intake")]
#[path="platform/about.rs"]
pub(crate) mod about;

#[cfg(feature="cube-intake")]
#[path="platform/terminal.rs"]
pub(crate) mod terminal;
