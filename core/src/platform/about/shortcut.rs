// SPDX-License-Identifier: Apache-2.0
//! P67 3.101.043. Subscribe to the two existing name labels on creation.
//! The system-brand label and the firmware's own gesture stay untouched.
use crate::{app, platform};
use core::{ffi::c_void, ptr};

static mut REGISTERED: bool = false;
static mut FAILED: bool = false;
static mut TAPS: u8 = 0;
static mut LAST: u64 = 0;

pub(super) unsafe fn registered() -> bool {
    REGISTERED
}

pub(crate) unsafe fn install() -> bool {
    if super::ensure_installed().is_err() {
        return false;
    }
    REGISTERED = true;
    !FAILED
}

unsafe fn labels() -> [*mut c_void; 2] {
    let value = super::SYMBOLS.native_about_name_slot;
    #[cfg(chaos_n67)]
    return [ptr::null_mut(), (value as *const *mut c_void).read_volatile()];
    #[cfg(not(chaos_n67))]
    [value - 4, value].map(|slot| (slot as *const *mut c_void).read_volatile())
}

pub(super) unsafe fn attach() {
    if !REGISTERED {
        return;
    }
    TAPS = 0;
    let objects = labels();
    let mut attached = false;
    for (i, object) in objects.into_iter().enumerate() {
        if object.is_null() || (i != 0 && object == objects[0]) {
            continue;
        }
        if platform::subscribe(object, click as *const () as _, 7, ptr::null_mut()) {
            platform::lvx_object_add_flag(object, platform::LV_OBJ_FLAG_CLICKABLE);
            attached = true;
        }
    }
    FAILED = !attached;
    if FAILED {
        app::suppress_entries(false);
    }
}

unsafe extern "C" fn click(event: *mut c_void) {
    if event.is_null()
        || !REGISTERED
        || !super::owns_callbacks()
        || !app::registered()
        || app::app_id() == 0
        || platform::lv_event_get_code(event) != 7
        || platform::p67_transitions::current_ids() != platform::about::PAGE_ID
    {
        return;
    }
    let origin = platform::motion_event_object(event);
    if origin.is_null() || !labels().contains(&origin) {
        return;
    }
    #[cfg(chaos_n67)]
    let now = platform::native_modules::monotonic_ms();
    #[cfg(not(chaos_n67))]
    let now = platform::p67_proxy::monotonic_ms();
    let Some(now) = now else {
        TAPS = 0;
        app::suppress_entries(false);
        return;
    };
    let gap = now.wrapping_sub(LAST);
    if TAPS != 0 && gap < 60 {
        return;
    }
    TAPS = if gap <= 800 { TAPS + 1 } else { 1 };
    LAST = now;
    if TAPS == 5 {
        TAPS = 0;
        platform::activity_page_goto(u32::from(app::app_id()) << 16, 0, 0, 0);
    }
}
