//! Append a "Chaos" row to the stock settings page.
//!
//! Older firmware has a global row adapter mirrored into the live list.
//! P67 v4 constructs a fresh adapter for every settings page. Its list setter
//! copies the table, so no callback or object address is retained by Core.
//! Both paths require the complete expected table before adding the row.

use core::ffi::c_void;
use core::ptr::read_volatile;
#[cfg(not(chaos_p67_v4))]
use core::ptr::write_volatile;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::app;
use crate::generated_symbols::*;
use crate::platform;

const SLOT_KIND: usize = 1;
const SLOT_CREATE: usize = 2;
const SLOT_BIND: usize = 3;
const SLOT_COUNT: usize = 5;

// 设置列表的行高只有 64，112 的启动器图标在这里会被裁掉上下两边。
const ICON: &[u8] = concat!(env!("CHAOS_ASSET_DIR"), "/settings_chaos_icon.bin\0").as_bytes();
const LABEL: &[u8] = b"Chaos\0";

#[cfg(chaos_p67_v4)]
static CONFIGURED: AtomicBool = AtomicBool::new(false);
#[cfg(not(chaos_p67_v4))]
static INSTALLED: AtomicBool = AtomicBool::new(false);
// The optional row remains installed. A temporary visibility preference
// never writes the loader switch or changes another adapter's callbacks.
static SUPPRESSED: AtomicBool = AtomicBool::new(false);
pub(crate) fn visible() -> bool {
    !SUPPRESSED.load(Ordering::Acquire)
}

#[cfg(not(chaos_p67_v4))]
fn valid_list(list: u32) -> bool {
    // The stock .043 settings list also lives in PSRAM while covered by
    // About. Require the entire adapter to lie in one known data region.
    #[cfg(all(feature = "cube-intake", any(chaos_application_service, chaos_p65, chaos_n67)))]
    return platform::live_record(list, SETTINGS_LIVE_VTABLE_OFFSET + 40);
    #[cfg(not(all(feature = "cube-intake", any(chaos_application_service, chaos_p65, chaos_n67))))]
    return list & 3 == 0 && (SETTINGS_RAM_START..=SETTINGS_RAM_END).contains(&list);
}

#[cfg(all(feature = "cube-intake", any(chaos_application_service, chaos_p65, chaos_n67)))]
pub(crate) unsafe fn suppress(hide: bool) {
    if SUPPRESSED.swap(hide, Ordering::AcqRel) == hide || !INSTALLED.load(Ordering::Acquire) {
        return;
    }
    let list = read_volatile(SYMBOLS.settings_list_head as *const u32);
    if list == 0 || list != read_volatile(SYMBOLS.settings_list_shadow as *const u32)
        || !valid_list(list)
        || read_table(SYMBOLS.settings_vtable) != replacement_table()
        || read_table((list + SETTINGS_LIVE_VTABLE_OFFSET) as usize) != replacement_table()
    {
        return;
    }
    let refresh: unsafe extern "C" fn(u32) = core::mem::transmute(SYMBOLS.settings_list_refresh);
    refresh(list);
}
static TRACE_STEPS: AtomicU32 = AtomicU32::new(0);

/// Diagnostic build: record each boundary at most once, including across
/// rebuild retries. The NSH shell remains usable when a UI callback blocks.
pub fn trace_step(step: u32, message: &[u8]) {
    if TRACE_STEPS.fetch_or(step, Ordering::AcqRel) & step == 0 {
        unsafe { crate::metrics::fs_write_file(b"/data/chaos/settings.trace\0".as_ptr(), message); }
    }
}

unsafe fn read_slot(table: usize, index: usize) -> u32 {
    read_volatile((table + index * 4) as *const u32)
}

#[cfg(not(chaos_p67_v4))]
unsafe fn write_slot(table: usize, index: usize, value: u32) {
    write_volatile((table + index * 4) as *mut u32, value)
}

unsafe fn original_count(list: u32, ctx: u32) -> u32 {
    let f: unsafe extern "C" fn(u32, u32) -> u32 = core::mem::transmute(SETTINGS_ORIGINAL_VTABLE[SLOT_COUNT] as usize);
    f(list, ctx)
}

fn plausible(n: u32) -> bool {
    (SETTINGS_MIN_ROWS..=SETTINGS_MAX_ROWS).contains(&n)
}

unsafe extern "C" fn row_count(list: u32, ctx: u32) -> u32 {
    let n = original_count(list, ctx);
    if visible() && plausible(n) { n + 1 } else { n }
}

unsafe extern "C" fn row_kind(list: u32, index: u32, ctx: u32) -> u32 {
    let n = original_count(list, ctx);
    if visible() && plausible(n) && index == n {
        return 0xfd; // the sentinel kind that makes the list render a row
    }
    if index < n {
        let f: unsafe extern "C" fn(u32, u32, u32) -> u32 =
            core::mem::transmute(SETTINGS_ORIGINAL_VTABLE[SLOT_KIND] as usize);
        return f(list, index, ctx);
    }
    0xff
}

pub(crate) unsafe extern "C" fn row_click(event: *mut c_void) {
    if event.is_null() || !visible() || app::app_id() == 0 {
        return;
    }
    if platform::lv_event_get_code(event) != 7 {
        return; // LV_EVENT_CLICKED
    }
    if !app::registered() {
        return;
    }
    // (app_id << 16) | 0 is the composite page key: entering Chaos from settings.
    platform::activity_page_goto((app::app_id() as u32) << 16, 0, 0, 0);
}

unsafe extern "C" fn row_create(list: u32, index: u32, ctx: u32) -> *mut c_void {
    let n = original_count(list, ctx);
    if list == 0 {
        return core::ptr::null_mut();
    }
    if index < n {
        let f: unsafe extern "C" fn(u32, u32, u32) -> *mut c_void =
            core::mem::transmute(SETTINGS_ORIGINAL_VTABLE[SLOT_CREATE] as usize);
        return f(list, index, ctx);
    }
    if !visible() || !plausible(n) || index != n {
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
    #[cfg(chaos_p67_v4)]
    for entry in [SYMBOLS.settings_row_title_mode, SYMBOLS.settings_row_secondary_mode] {
        let set: unsafe extern "C" fn(*mut c_void, u8) = core::mem::transmute(entry);
        set(row, 1);
    }
    let variant = if cfg!(chaos_p67_v4) { 9 } else { 10 };
    configure(row, ICON.as_ptr(), LABEL.as_ptr(), core::ptr::null(), 0, 0, variant);
    platform::lv_obj_add_event_cb(row, row_click as *const () as *const c_void, 7, core::ptr::null_mut());
    #[cfg(chaos_p67_v4)]
    {
        let layout: unsafe extern "C" fn(*mut c_void) = core::mem::transmute(SYMBOLS.settings_row_layout);
        let height: unsafe extern "C" fn(*mut c_void) -> i32 = core::mem::transmute(SYMBOLS.settings_row_height);
        let set: unsafe extern "C" fn(*mut c_void, i32) = core::mem::transmute(SYMBOLS.settings_row_set_height);
        platform::lv_obj_clear_flag(row, platform::LV_OBJ_FLAG_SCROLLABLE);
        layout(row);
        let h = height(row);
        if h > 0 { set(row, h); }
    }
    row
}

unsafe extern "C" fn row_bind(list: u32, row: u32, index: u32, ctx: u32) {
    let n = original_count(list, ctx);
    if list == 0 || row == 0 {
        return;
    }
    if index < n {
        let f: unsafe extern "C" fn(u32, u32, u32, u32) =
            core::mem::transmute(SETTINGS_ORIGINAL_VTABLE[SLOT_BIND] as usize);
        f(list, row, index, ctx);
    } else if visible() && plausible(n) && index == n {
        #[cfg(chaos_p67_v4)]
        let update: unsafe extern "C" fn(*mut c_void, *const u8, *const u8, *const u8, i32, u8) =
            core::mem::transmute(SYMBOLS.settings_row_update);
        #[cfg(not(chaos_p67_v4))]
        let update: unsafe extern "C" fn(*mut c_void, *const u8, *const u8, *const u8, i32, u8) -> i32 =
            core::mem::transmute(SYMBOLS.settings_row_update);
        update(row as *mut c_void, ICON.as_ptr(), LABEL.as_ptr(), core::ptr::null(), 0, 1);
    }
}

unsafe fn read_table(address: usize) -> [u32; 10] {
    let mut words = [0; 10];
    for (i, word) in words.iter_mut().enumerate() {
        *word = read_slot(address, i);
    }
    words
}

fn replacement_table() -> [u32; 10] {
    let mut table = SETTINGS_ORIGINAL_VTABLE;
    table[SLOT_KIND] = row_kind as *const () as usize as u32 | 1;
    table[SLOT_CREATE] = row_create as *const () as usize as u32 | 1;
    table[SLOT_BIND] = row_bind as *const () as usize as u32 | 1;
    table[SLOT_COUNT] = row_count as *const () as usize as u32 | 1;
    table
}

// Decide every write before changing either table. An unknown live table can
// be a page in transition; an unknown global table belongs to another owner.
#[cfg(not(chaos_p67_v4))]
fn preflight(global: &[u32; 10], live: Option<&[u32; 10]>, installed: bool) -> Result<bool, i32> {
    let replacement = replacement_table();
    let expected = if installed { &replacement } else { &SETTINGS_ORIGINAL_VTABLE };
    if global != expected {
        return Err(-301);
    }
    match live {
        None => Ok(false),
        Some(table) if table == &SETTINGS_ORIGINAL_VTABLE => Ok(true),
        Some(table) if installed && table == &replacement => Ok(false),
        Some(_) => Err(-303),
    }
}

/// A v4 list can be recreated without notifying the app. A foreign owner
/// always stops observation. Never remember a list pointer across UI ticks.
pub fn retry_after(result: i32) -> bool {
    result == -303 || (cfg!(chaos_p67_v4) && matches!(result, 0 | -304))
}

const CFG_PATH: &[u8] = b"/data/chaos/settings.cfg\0";

/// Whether the loader's "注入到设置" switch is on.
///
/// # Safety
/// Reads through the host file shim; UI thread.
pub unsafe fn enabled() -> bool {
    // Like the global adapter this option is selected once per Core start.
    // While observing new v4 lists there is no recurring file access.
    #[cfg(chaos_p67_v4)]
    if CONFIGURED.load(Ordering::Acquire) { return true; }
    // Require EOF after the switch. A longer record may have a valid prefix.
    let mut bytes = [0u8; 2];
    let n = crate::metrics::chaos_fs_read(CFG_PATH.as_ptr(), bytes.as_mut_ptr(), bytes.len() as u32);
    let enabled = n == 1 && bytes[0] == 1;
    #[cfg(chaos_p67_v4)]
    CONFIGURED.store(enabled, Ordering::Release);
    enabled
}

/// Install the extra row. Returns 0 on success, negative on a refused precondition.
///
/// # Safety
/// Must run on the UI thread; it rewrites callbacks the settings page is using.
#[cfg(not(chaos_p67_v4))]
pub unsafe fn install() -> i32 {
    if !app::registered() {
        return -102;
    }
    let table = SYMBOLS.settings_vtable;
    let installed = INSTALLED.load(Ordering::Acquire);
    trace_step(2, b"02 global-preflight\n");
    let global = read_table(table);
    // Refuse a foreign global hook even if the live page is rebuilding.
    if let Err(code) = preflight(&global, None, installed) {
        return code;
    }

    trace_step(4, b"03 live-preflight\n");
    let list = read_volatile(SYMBOLS.settings_list_head as *const u32);
    let shadow = read_volatile(SYMBOLS.settings_list_shadow as *const u32);
    if list != shadow {
        return -303;
    }
    let live = if list == 0 {
        None
    } else {
        if !valid_list(list) {
            return -303;
        }
        Some(read_table((list + SETTINGS_LIVE_VTABLE_OFFSET) as usize))
    };
    let refresh_live = match preflight(&global, live.as_ref(), installed) {
        Ok(refresh) => refresh,
        Err(code) => return code,
    };
    let replacement = replacement_table();
    trace_step(8, b"04 patch-callbacks\n");
    for slot in [SLOT_KIND, SLOT_CREATE, SLOT_BIND, SLOT_COUNT] {
        write_slot(table, slot, replacement[slot]);
        if refresh_live {
            write_slot((list + SETTINGS_LIVE_VTABLE_OFFSET) as usize, slot, replacement[slot]);
        }
    }
    INSTALLED.store(true, Ordering::Release);
    if refresh_live {
        trace_step(16, b"05 refresh-begin\n");
        let refresh: unsafe extern "C" fn(u32) = core::mem::transmute(SYMBOLS.settings_list_refresh);
        refresh(list);
        trace_step(32, b"06 refresh-returned\n");
    }
    0
}

/// Attach once per live v4 settings list, after the firmware has published
/// both references. -304 means that no page is open; leave the last report.
#[cfg(chaos_p67_v4)]
pub unsafe fn install() -> i32 {
    if !app::registered() { return -102; }
    let ctx = read_volatile(SYMBOLS.settings_context as *const u32);
    if ctx == 0 { return -304; }
    if !platform::live_record(ctx, 12) { return -301; }
    let list = read_slot(ctx as usize, 0);
    if list == 0 || list != read_slot(ctx as usize, 1) { return -303; }
    if !platform::live_record(list, 0x554) || read_slot(list as usize, 0) != SYMBOLS.settings_list_class as u32 {
        return -301;
    }
    let address = (list + SETTINGS_LIVE_VTABLE_OFFSET) as usize;
    let live = read_table(address);
    let replacement = replacement_table();
    if live == replacement { return 0; }
    if live != SETTINGS_ORIGINAL_VTABLE { return -301; }
    if !plausible(original_count(list, live[0])) { return -303; }
    let set: unsafe extern "C" fn(u32, *const u32) =
        core::mem::transmute(SYMBOLS.settings_list_set_adapter);
    let refresh: unsafe extern "C" fn(u32) = core::mem::transmute(SYMBOLS.settings_list_refresh);
    set(list, replacement.as_ptr());
    if read_table(address) != replacement { return -301; }
    refresh(list);
    0
}

#[cfg(all(test, not(chaos_p67_v4)))]
mod tests {
    use super::*;

    #[test]
    fn foreign_owner_is_rejected_before_any_write() {
        let mut foreign = SETTINGS_ORIGINAL_VTABLE;
        foreign[SLOT_COUNT] += 2; // still Thumb, but not the verified callback
        assert_eq!(preflight(&foreign, None, false), Err(-301));
        assert_eq!(preflight(&foreign, Some(&SETTINGS_ORIGINAL_VTABLE), false), Err(-301));
        let mut foreign_live = SETTINGS_ORIGINAL_VTABLE;
        foreign_live[0] = 4; // even an unwrapped slot must match
        assert_eq!(preflight(&SETTINGS_ORIGINAL_VTABLE, Some(&foreign_live), false), Err(-303));
    }

    #[test]
    fn absent_live_and_already_patched_lists_have_distinct_plans() {
        assert_eq!(preflight(&SETTINGS_ORIGINAL_VTABLE, None, false), Ok(false));
        assert_eq!(preflight(&SETTINGS_ORIGINAL_VTABLE, Some(&SETTINGS_ORIGINAL_VTABLE), false), Ok(true));
        let patched = replacement_table();
        assert_eq!(preflight(&patched, Some(&patched), true), Ok(false));
        assert_eq!(preflight(&patched, Some(&SETTINGS_ORIGINAL_VTABLE), true), Ok(true));
        assert_eq!(preflight(&patched, None, false), Err(-301));
    }

    #[test]
    fn a_long_rebuild_still_gets_a_chance_to_install() {
        for _ in 0..40 { assert!(retry_after(-303)); }
        for result in [0, -301, -102, -1] { assert!(!retry_after(result)); }
        assert!(plausible(9));
        assert!(plausible(10));
        assert!(!plausible(8));
        assert!(!plausible(11));
    }
}
