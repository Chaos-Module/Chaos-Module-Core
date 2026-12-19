//! .031 builds twelve native rows and pins the title as the last child.
//! Follow the live title slot on the UI thread. Never edit the stock page
//! record or cache parent/row pointers across page destruction.
use crate::{app, components, generated_symbols::*, platform};
use core::{
    ffi::c_void,
    mem, ptr,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};

type Obj = *mut c_void;
const ICON: &[u8] = concat!(env!("CHAOS_ASSET_DIR"), "/settings_chaos_icon.bin\0").as_bytes();
static CONFIGURED: AtomicBool = AtomicBool::new(false);
static SUPPRESSED: AtomicBool = AtomicBool::new(false);
static ROW: AtomicU32 = AtomicU32::new(0);

unsafe fn installed_row() -> Option<Obj> {
    let title = ptr::read_volatile(SYMBOLS.settings_title as *const Obj);
    if title.is_null()
        || !platform::live_record(title as u32, 8)
        || !is_class(title, SYMBOLS.settings_title_class)
    {
        return None;
    }
    let list = parent(title);
    if !is_class(list, SYMBOLS.settings_content_class) {
        return None;
    }
    let page = SYMBOLS.settings_page as *const u32;
    let root = page.add(12).read_volatile();
    if page.add(5).read_volatile() != SETTINGS_PAGE_KEY
        || page.add(19).read_volatile() as usize != SYMBOLS.settings_create
        || !platform::live_record(root, 8)
        || parent(list) as u32 != root
    {
        return None;
    }
    let count: unsafe extern "C" fn(Obj) -> u32 = mem::transmute(SYMBOLS.lv_obj_get_child_count);
    let child: unsafe extern "C" fn(Obj, i32) -> Obj = mem::transmute(SYMBOLS.lv_obj_get_child);
    let n = count(list);
    if n != SETTINGS_ROWS + 2 || child(list, SETTINGS_ROWS as i32) != title {
        return None;
    }
    let row = child(list, (SETTINGS_ROWS + 1) as i32);
    (platform::live_record(row as u32, 8)
        && parent(row) == list
        && ROW.load(Ordering::Acquire) == row as u32)
        .then_some(row)
}

pub(crate) unsafe fn suppress(hide: bool) {
    SUPPRESSED.store(hide, Ordering::Release);
    if let Some(row) = installed_row() {
        if hide {
            platform::lvx_object_add_flag(row, platform::LV_OBJ_FLAG_HIDDEN);
        } else {
            platform::lv_obj_clear_flag(row, platform::LV_OBJ_FLAG_HIDDEN);
        }
    }
}

pub unsafe fn enabled() -> bool {
    if CONFIGURED.load(Ordering::Acquire) {
        return true;
    }
    let mut value = [0u8; 2];
    let n = crate::io::chaos_fs_read(
        b"/data/chaos/settings.cfg\0".as_ptr(),
        value.as_mut_ptr(),
        2,
    );
    let enabled = n == 1 && value[0] == 1;
    CONFIGURED.store(enabled, Ordering::Release);
    enabled
}

pub fn retry_after(rc: i32) -> bool {
    matches!(rc, 0 | -303 | -304)
}

unsafe extern "C" fn launch(event: Obj) {
    if !event.is_null()
        && platform::lv_event_get_code(event) == 7
        && !SUPPRESSED.load(Ordering::Acquire)
        && app::registered()
        && app::app_id() != 0
    {
        platform::activity_page_goto(u32::from(app::app_id()) << 16, 0, 0, 0);
    }
}

unsafe fn is_class(object: Obj, class: usize) -> bool {
    platform::live_record(object as u32, 8) && object.cast::<usize>().read() == class
}

unsafe fn parent(object: Obj) -> Obj {
    object.cast::<Obj>().add(1).read()
}

pub unsafe fn install() -> i32 {
    if !app::registered() {
        return -102;
    }
    let title = ptr::read_volatile(SYMBOLS.settings_title as *const Obj);
    if title.is_null() {
        return -304;
    }
    let page = SYMBOLS.settings_page as *const u32;
    if page.add(5).read_volatile() != SETTINGS_PAGE_KEY
        || page.add(19).read_volatile() as usize != SYMBOLS.settings_create
    {
        return -301;
    }
    let root = page.add(12).read_volatile();
    if !platform::live_record(root, 8) || !is_class(title, SYMBOLS.settings_title_class) {
        return -303;
    }
    let list = parent(title);
    if !is_class(list, SYMBOLS.settings_content_class) || parent(list) as u32 != root {
        return -303;
    }
    let count: unsafe extern "C" fn(Obj) -> u32 = mem::transmute(SYMBOLS.lv_obj_get_child_count);
    let child: unsafe extern "C" fn(Obj, i32) -> Obj = mem::transmute(SYMBOLS.lv_obj_get_child);
    // The native page always has the title plus its twelve rows. Do not
    // append to a partial or already extended page, even after a rebuild.
    let n = count(list);
    if n == SETTINGS_ROWS + 2 {
        return -304;
    }
    if n != SETTINGS_ROWS + 1 || child(list, SETTINGS_ROWS as i32) != title {
        return -303;
    }
    let mut last = ptr::null_mut();
    for index in 0..SETTINGS_ROWS {
        last = child(list, index as i32);
        if !is_class(last, SYMBOLS.settings_row_class) || parent(last) != list {
            return -303;
        }
    }
    let row = chaos_ui::watch_settings_shortcut(
        &components::backend(),
        &components::image_backend(),
        list,
        b"Chaos\0",
        ICON.as_ptr().cast(),
        launch,
    );
    if row.is_null() {
        return -303;
    }
    ROW.store(row as u32, Ordering::Release);
    if SUPPRESSED.load(Ordering::Acquire) {
        platform::lvx_object_add_flag(row, platform::LV_OBJ_FLAG_HIDDEN);
    }
    let align: unsafe extern "C" fn(Obj, Obj, u32, i32, i32) =
        mem::transmute(SYMBOLS.lv_obj_align_to);
    align(row, last, 14, 0, 8);
    0
}
