//! Typed adapters for the verified manual registration subset.
use crate::{app::LauncherAppDescriptor, generated_symbols::*};
use core::{ffi::c_void, mem::transmute, ptr};
type Obj = *mut c_void;
type TimerCallback = extern "C" fn(Obj);

pub unsafe fn schedule(cb: TimerCallback, ms: u32, data: Obj) -> Obj {
    transmute::<usize, unsafe extern "C" fn(TimerCallback, u32, Obj) -> Obj>(LV_TIMER_CREATE)(
        cb, ms, data,
    )
}
pub unsafe fn delete_timer(timer: Obj) {
    transmute::<usize, unsafe extern "C" fn(Obj)>(LV_TIMER_DEL)(timer)
}
pub unsafe fn app_lookup(id: u32) -> Obj {
    transmute::<usize, unsafe extern "C" fn(u32) -> Obj>(APP_LOOKUP)(id)
}
pub unsafe fn app_install(desc: *const c_void, pages: *const *const c_void, count: u32) {
    transmute::<usize, unsafe extern "C" fn(*const c_void, *const *const c_void, u32)>(APP_INSTALL)(
        desc, pages, count,
    )
}
pub unsafe fn owns_page(installed: Obj, page: *const c_void) -> bool {
    let app = &*installed.cast::<LauncherAppDescriptor>();
    let registry = app.page_registry.cast::<u32>();
    !app.package_name.is_null()
        && !app.launcher_icon_resource.is_null()
        && !registry.is_null()
        && ptr::read(registry) == 1
        && ptr::read(registry.add(1)) != 0
        && ptr::read(registry.add(2)) == page as u32
}
pub unsafe fn app_launcher_add(id: u16) {
    transmute::<usize, unsafe extern "C" fn(u16)>(APP_LAUNCHER_ADD)(id)
}

pub unsafe extern "C" fn image(parent: Obj, path: *const u8) -> Obj {
    let obj = transmute::<usize, unsafe extern "C" fn(Obj, u32) -> Obj>(LV_IMAGE_CREATE)(parent, 0);
    if !obj.is_null() {
        transmute::<usize, unsafe extern "C" fn(Obj, *const u8)>(LV_IMAGE_SET_SRC)(obj, path);
    }
    obj
}
pub unsafe extern "C" fn text(parent: Obj, value: *const u8) -> Obj {
    let obj = transmute::<usize, unsafe extern "C" fn(Obj) -> Obj>(LVX_LABEL_CREATE)(parent);
    if !obj.is_null() {
        transmute::<usize, unsafe extern "C" fn(Obj, *const u8)>(LV_LABEL_SET_TEXT_STATIC)(
            obj, value,
        );
    }
    obj
}
pub unsafe extern "C" fn align(obj: Obj, mode: u32, x: i32, y: i32) {
    transmute::<usize, unsafe extern "C" fn(Obj, u32, i32, i32)>(LVX_OBJECT_ALIGN)(obj, mode, x, y)
}

pub unsafe fn report(message: &[u8]) -> bool {
    let open = transmute::<usize, unsafe extern "C" fn(*const u8, i32, i32) -> i32>(NUTTX_OPEN);
    let write = transmute::<usize, unsafe extern "C" fn(i32, *const u8, usize) -> i32>(NUTTX_WRITE);
    let close = transmute::<usize, unsafe extern "C" fn(i32) -> i32>(NUTTX_CLOSE);
    let fd = open(
        b"/data/chaos/core-registration.state\0".as_ptr(),
        STATUS_OPEN_FLAGS,
        STATUS_MODE,
    );
    if fd < 0 {
        return false;
    }
    let written = write(fd, message.as_ptr(), message.len());
    close(fd) == 0 && written == message.len() as i32
}
