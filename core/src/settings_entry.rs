//! Append a "Chaos" row to the stock settings page.
//!
//! How the settings page works on this firmware: it is a container whose four
//! row callbacks live in a global vtable — kind / create / bind / count. There
//! is no "add a row" API. To appear in the list you wrap all four and report one
//! extra row, which is what the old supervisor did and what this module does.
//!
//! Two things make this safe enough to ship:
//!
//! * before touching anything, the vtable must still hold exactly the function
//!   pointers we recorded. A different firmware build leaves it untouched
//!   instead of writing garbage into its row callbacks.
//! * the live list head is checked against the same expectation, and the
//!   shadow pointer must equal it, otherwise the page is mid-rebuild and we wait.

use core::ffi::c_void;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicBool, Ordering};

use crate::app;
use crate::generated_symbols::*;
use crate::platform;

const SLOT_KIND: usize = 1;
const SLOT_CREATE: usize = 2;
const SLOT_BIND: usize = 3;
const SLOT_COUNT: usize = 5;

/// Settings pages have between 9 and 32 rows. Anything outside that means we are
/// looking at a different container, and appending would be wrong.
const MIN_ROWS: u32 = 9;
const MAX_ROWS: u32 = 32;

const ICON: &[u8] = b"/data/chaos/assets/chaos_icon.bin\0";
const LABEL: &[u8] = b"Chaos\0";

static INSTALLED: AtomicBool = AtomicBool::new(false);

static mut ORIGINAL: [u32; 10] = [0; 10];

unsafe fn read_slot(table: u32, index: usize) -> u32 {
    read_volatile((table as usize + index * 4) as *const u32)
}

unsafe fn write_slot(table: u32, index: usize, value: u32) {
    write_volatile((table as usize + index * 4) as *mut u32, value)
}

unsafe fn original_count(list: u32, ctx: u32) -> u32 {
    let f: unsafe extern "C" fn(u32, u32) -> u32 = core::mem::transmute(ORIGINAL[SLOT_COUNT] as usize);
    f(list, ctx)
}

fn plausible(n: u32) -> bool {
    (MIN_ROWS..=MAX_ROWS).contains(&n)
}

unsafe extern "C" fn row_count(list: u32, ctx: u32) -> u32 {
    let n = original_count(list, ctx);
    if plausible(n) { n + 1 } else { n }
}

unsafe extern "C" fn row_kind(list: u32, index: u32, ctx: u32) -> u32 {
    let n = original_count(list, ctx);
    if plausible(n) && index == n {
        return 0xfd; // the sentinel kind that makes the list render a row
    }
    if index < n {
        let f: unsafe extern "C" fn(u32, u32, u32) -> u32 =
            core::mem::transmute(ORIGINAL[SLOT_KIND] as usize);
        return f(list, index, ctx);
    }
    0xff
}

unsafe extern "C" fn row_click(event: *mut c_void) {
    if event.is_null() || app::CHAOS_APP_ID == 0 {
        return;
    }
    if platform::lv_event_get_code(event) != 7 {
        return; // LV_EVENT_CLICKED
    }
    if !app::registered() {
        return;
    }
    // (app_id << 16) | 0 is the composite page key: entering Chaos from settings.
    platform::activity_page_goto((app::CHAOS_APP_ID as u32) << 16, 0, 0, 0);
}

unsafe extern "C" fn row_create(list: u32, index: u32, ctx: u32) -> *mut c_void {
    let n = original_count(list, ctx);
    if list == 0 {
        return core::ptr::null_mut();
    }
    if index < n {
        let f: unsafe extern "C" fn(u32, u32, u32) -> *mut c_void =
            core::mem::transmute(ORIGINAL[SLOT_CREATE] as usize);
        return f(list, index, ctx);
    }
    if !plausible(n) || index != n {
        return core::ptr::null_mut();
    }

    let create_row: unsafe extern "C" fn(u32) -> *mut c_void =
        core::mem::transmute(SYMBOLS.settings_row_create);
    let row = create_row(list);
    if row.is_null() {
        return row;
    }
    let configure: unsafe extern "C" fn(*mut c_void, *const u8, *const u8, *const u8, i32, u8, u8) =
        core::mem::transmute(SYMBOLS.settings_row_config);
    configure(row, ICON.as_ptr(), LABEL.as_ptr(), core::ptr::null(), 0, 0, 10);
    platform::lv_obj_add_event_cb(row, row_click as *const () as *const c_void, 7, core::ptr::null_mut());
    row
}

unsafe extern "C" fn row_bind(list: u32, row: u32, index: u32, ctx: u32) {
    let n = original_count(list, ctx);
    if list == 0 || row == 0 {
        return;
    }
    if index < n {
        let f: unsafe extern "C" fn(u32, u32, u32, u32) =
            core::mem::transmute(ORIGINAL[SLOT_BIND] as usize);
        f(list, row, index, ctx);
    } else if plausible(n) && index == n {
        let update: unsafe extern "C" fn(*mut c_void, *const u8, *const u8, *const u8, i32, u8) -> i32 =
            core::mem::transmute(SYMBOLS.settings_row_update);
        update(row as *mut c_void, ICON.as_ptr(), LABEL.as_ptr(), core::ptr::null(), 0, 1);
    }
}

unsafe fn vtable_matches(table: u32, expect: &[u32; 10]) -> bool {
    (0..10).all(|i| read_slot(table, i) == expect[i])
}

const CFG_PATH: &[u8] = b"/data/chaos/settings.cfg\0";

/// Whether the loader's "注入到设置" switch is on.
///
/// # Safety
/// Reads through the host file shim; UI thread.
pub unsafe fn enabled() -> bool {
    let mut byte = [0u8; 1];
    let n = crate::metrics::chaos_fs_read(CFG_PATH.as_ptr(), byte.as_mut_ptr(), 1);
    n == 1 && byte[0] == 1
}

/// Install the extra row. Returns 0 on success, negative on a refused precondition.
///
/// # Safety
/// Must run on the UI thread; it rewrites callbacks the settings page is using.
pub unsafe fn install() -> i32 {
    if !app::registered() {
        return -102;
    }
    let table = SYMBOLS.settings_vtable as u32;

    if !INSTALLED.load(Ordering::Acquire) {
        let mut current = [0u32; 10];
        for (i, slot) in current.iter_mut().enumerate() {
            *slot = read_slot(table, i);
        }
        // The four callbacks we wrap must be real thumb pointers.
        for i in [SLOT_KIND, SLOT_CREATE, SLOT_BIND, SLOT_COUNT] {
            if current[i] == 0 || current[i] & 1 == 0 {
                return -301;
            }
        }
        ORIGINAL = current;
    }

    let mut replacement = ORIGINAL;
    replacement[SLOT_KIND] = row_kind as *const () as u32 | 1;
    replacement[SLOT_CREATE] = row_create as *const () as u32 | 1;
    replacement[SLOT_BIND] = row_bind as *const () as u32 | 1;
    replacement[SLOT_COUNT] = row_count as *const () as u32 | 1;

    let expected: &[u32; 10] = if INSTALLED.load(Ordering::Acquire) { &replacement } else { &ORIGINAL };
    if !vtable_matches(table, expected) {
        return -301;
    }

    let list = read_volatile(SYMBOLS.settings_list_head as *const u32);
    let shadow = read_volatile(SYMBOLS.settings_list_shadow as *const u32);
    if list != shadow {
        return -303; // page is mid-rebuild; try again next tick
    }

    let mut live = 0u32;
    if list != 0 {
        if list & 3 != 0 || list >> 24 != 0x20 || list & 0xffffff > 0xfff000 {
            return -303;
        }
        let mirrored = list + 0x5c;
        if vtable_matches(mirrored, &replacement) {
            if !INSTALLED.load(Ordering::Acquire) {
                return -303;
            }
        } else if vtable_matches(mirrored, &ORIGINAL) {
            live = mirrored;
        } else {
            return -303;
        }
    }

    for i in [SLOT_KIND, SLOT_CREATE, SLOT_BIND, SLOT_COUNT] {
        write_slot(table, i, replacement[i]);
        if live != 0 {
            write_slot(live, i, replacement[i]);
        }
    }
    INSTALLED.store(true, Ordering::Release);

    if live != 0 {
        let refresh: unsafe extern "C" fn(u32) = core::mem::transmute(SYMBOLS.settings_list_refresh);
        refresh(list);
    }
    0
}
