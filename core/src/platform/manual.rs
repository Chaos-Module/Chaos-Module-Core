//! Typed adapters for the verified manual registration subset.
use crate::{app::LauncherAppDescriptor, generated_symbols::*};
use core::{ffi::c_void, mem::transmute, ptr};
#[path = "p65_usage.rs"]
mod usage;

pub unsafe fn read_storage(out: *mut u8, len: u32) -> i32 {
    if out.is_null() || !(1..=1024).contains(&len) {
        return -22;
    }
    usage::read(NUTTX_STATFS, out, len)
}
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

// The firmware's .031 LVGL property table is checked against the AP in
// run_p65_firmware_checks.py. Main part, default state, 32-bit style union.
unsafe fn style(obj: Obj, key: u32, value: u32) {
    transmute::<usize, unsafe extern "C" fn(Obj, u32, u32, u32)>(LV_OBJ_SET_LOCAL_STYLE_PROP)(
        obj, key, value, 0,
    )
}
unsafe extern "C" fn create(parent: Obj) -> Obj {
    transmute::<usize, unsafe extern "C" fn(Obj, u32) -> Obj>(LV_OBJ_CREATE)(parent, 0)
}
unsafe extern "C" fn label(parent: Obj) -> Obj {
    transmute::<usize, unsafe extern "C" fn(Obj) -> Obj>(LVX_LABEL_CREATE)(parent)
}
unsafe extern "C" fn set_text(obj: Obj, text: *const u8) {
    transmute::<usize, unsafe extern "C" fn(Obj, *const u8)>(LVX_LABEL_SET_TEXT)(obj, text)
}
unsafe extern "C" fn set_size(obj: Obj, w: i32, h: i32) {
    style(obj, 1, w as u32);
    style(obj, 2, h as u32)
}
unsafe extern "C" fn add(obj: Obj, f: u32) {
    transmute::<usize, unsafe extern "C" fn(Obj, u32)>(LVX_OBJECT_ADD_FLAG)(obj, f)
}
unsafe extern "C" fn clear(obj: Obj, f: u32) {
    transmute::<usize, unsafe extern "C" fn(Obj, u32)>(LV_OBJ_CLEAR_FLAG)(obj, f)
}
unsafe extern "C" fn flatten(obj: Obj) {
    transmute::<usize, unsafe extern "C" fn(Obj)>(LV_OBJ_REMOVE_STYLE_ALL)(obj)
}
unsafe extern "C" fn background(obj: Obj, color: u32) {
    style(obj, 28, color);
    style(obj, 29, 255)
}
unsafe extern "C" fn radius(obj: Obj, r: i32) {
    style(obj, 12, r as u32)
}
unsafe extern "C" fn color(obj: Obj, c: u32) {
    style(obj, 88, c);
    style(obj, 89, 255)
}
// UI thread only. One resident reference per size for the lifetime of the KO.
unsafe extern "C" fn font(obj: Obj, size: i32) {
    static mut FONTS: [Obj; 4] = [ptr::null_mut(); 4];
    let index = match size {
        24 => 0,
        28 => 1,
        32 => 2,
        36 => 3,
        _ => return,
    };
    if FONTS[index].is_null() {
        FONTS[index] = transmute::<usize, unsafe extern "C" fn(*const u8, i32, u32) -> Obj>(
            LVX_FONT_CREATE,
        )(b"MiSans-Regular\0".as_ptr(), size, 0);
    }
    if !FONTS[index].is_null() {
        style(obj, 90, FONTS[index] as u32)
    }
}
type Callback = unsafe extern "C" fn(Obj);
unsafe fn bind(obj: Obj, cb: Callback, event: u32) -> bool {
    !transmute::<usize, unsafe extern "C" fn(Obj, Callback, u32, Obj) -> Obj>(LV_OBJ_ADD_EVENT_CB)(
        obj,
        cb,
        event,
        ptr::null_mut(),
    )
    .is_null()
}
pub unsafe extern "C" fn click(obj: Obj, cb: Callback) {
    bind(obj, cb, 7);
}
pub unsafe fn on_delete(obj: Obj, cb: Callback) -> bool {
    bind(obj, cb, 35)
}
pub unsafe fn configure_scroll(obj: Obj) {
    transmute::<usize, unsafe extern "C" fn(Obj, u32)>(LV_OBJ_SET_SCROLL_DIR)(obj, 12);
    transmute::<usize, unsafe extern "C" fn(Obj, u32)>(LV_OBJ_SET_SCROLLBAR_MODE)(obj, 0);
}
unsafe extern "C" fn source(parent: Obj, src: *const c_void) -> Obj {
    image(parent, src.cast())
}
pub const IMAGES: chaos_ui::ImageBackend = chaos_ui::ImageBackend { create: source };
pub const UI: chaos_ui::Backend = chaos_ui::Backend {
    label_create: label,
    label_set_text: set_text,
    object_create: create,
    object_set_size: set_size,
    object_align: align,
    object_add_flag: add,
    object_clear_flag: clear,
    object_flatten: flatten,
    object_set_bg: background,
    object_set_radius: radius,
    label_set_color: color,
    label_set_font_size: font,
    object_on_click: click,
};
pub unsafe fn local_time() -> [u8; 6] {
    let mut ts = [0i64; 2];
    if transmute::<usize, unsafe extern "C" fn(i32, *mut i64) -> i32>(NUTTX_CLOCK_GETTIME)(
        0,
        ts.as_mut_ptr(),
    ) != 0
        || ts[0] < 0
        || ts[0] > u32::MAX as i64
    {
        return *b"--:--\0";
    }
    let minutes = (ts[0] as u32 / 60 + 480) % 1440;
    let h = (minutes / 60) as u8;
    let m = (minutes % 60) as u8;
    [48 + h / 10, 48 + h % 10, b':', 48 + m / 10, 48 + m % 10, 0]
}

#[no_mangle]
pub unsafe extern "C" fn chaos_fs_read(path: *const u8, out: *mut u8, cap: u32) -> i32 {
    if path.is_null() || out.is_null() || cap == 0 || cap > 1024 {
        return -1;
    }
    let fd = transmute::<usize, unsafe extern "C" fn(*const u8, i32, i32) -> i32>(NUTTX_OPEN)(
        path, 1, 0,
    );
    if fd < 0 {
        return -1;
    }
    let n = transmute::<usize, unsafe extern "C" fn(i32, *mut u8, u32) -> i32>(NUTTX_READ)(
        fd, out, cap,
    );
    transmute::<usize, unsafe extern "C" fn(i32) -> i32>(NUTTX_CLOSE)(fd);
    n
}

pub unsafe fn back() {
    transmute::<usize, unsafe extern "C" fn()>(ACTIVITY_PAGE_BACK)()
}
