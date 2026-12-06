//! Screen touch-palm ("遮盖熄屏") switch shared with Cube modules.
//!
//! p67 3.101.043 keeps the palm byte in the screen service state at
//! `0x2013_F43A` (+0xD2) and refreshes it through `0x0CA7_14B4`. Core writes
//! that RAM field directly; the firmware setter at `0x0CA7_290C` also writes a
//! persist property, which a user switch must not do. n67 has no verified
//! address for this field, so the capability reports unavailable instead of
//! borrowing p67's address.

#[cfg(not(chaos_lvgl8))]
use crate::platform;
#[cfg(not(chaos_lvgl8))]
use core::sync::atomic::{AtomicU8, Ordering};

/// 0 = nothing to write, otherwise the pending value plus one.
#[cfg(not(chaos_lvgl8))]
static PENDING: AtomicU8 = AtomicU8::new(0);

#[cfg(not(chaos_lvgl8))]
const CONFIG: &[u8] = b"/data/chaos/disable-touch-palm.cfg\0";
#[cfg(not(chaos_lvgl8))]
const CONFIG_STAGE: &[u8] = b"/data/chaos/disable-touch-palm.cfg.tmp\0";

/// 1 = the user disabled palm rejection (关闭遮盖熄屏), 0 = firmware default.
/// Negative values mean the capability is unavailable on this target.
pub(crate) fn get() -> i32 {
    #[cfg(chaos_lvgl8)]
    {
        -5
    }
    #[cfg(not(chaos_lvgl8))]
    unsafe {
        let palm = core::ptr::read_volatile(
            crate::generated_symbols::SYMBOLS.screen_touch_palm as *const u8,
        );
        (palm == 0) as i32
    }
}

/// Apply and persist the switch. 0 = applied; the preference file is written
/// by the Core worker on its next pass. Negative = rejected or unavailable.
pub(crate) fn set(value: u32) -> i32 {
    if value > 1 {
        return -22;
    }
    #[cfg(chaos_lvgl8)]
    {
        let _ = value;
        -5
    }
    #[cfg(not(chaos_lvgl8))]
    {
        apply(value == 1);
        PENDING.store(value as u8 + 1, Ordering::Release);
        0
    }
}

/// Persist the last switch value. Runs on the Core worker: the UI owner must
/// not open files, and a failed write stays pending for the next pass.
#[cfg(not(chaos_lvgl8))]
pub(crate) fn flush() {
    let pending = PENDING.load(Ordering::Acquire);
    if pending == 0 {
        return;
    }
    if save(pending - 1) {
        let _ = PENDING.compare_exchange(pending, 0, Ordering::AcqRel, Ordering::Acquire);
    }
}

/// Restore the saved preference once at startup, after the UI owner exists.
#[cfg(not(chaos_lvgl8))]
pub(crate) fn restore() {
    let value = read().unwrap_or(0);
    apply(value == 1);
}

#[cfg(not(chaos_lvgl8))]
fn apply(disable: bool) {
    unsafe {
        core::ptr::write_volatile(
            crate::generated_symbols::SYMBOLS.screen_touch_palm as *mut u8,
            (!disable) as u8,
        );
        let refresh: unsafe extern "C" fn() = core::mem::transmute(
            crate::generated_symbols::SYMBOLS.screen_touch_palm_refresh as usize,
        );
        refresh();
    }
}

/// The stored byte is authoritative for the switch position; a missing or
/// malformed file means the firmware default (palm rejection on).
#[cfg(not(chaos_lvgl8))]
fn read() -> Option<u8> {
    let mut byte = 0u8;
    let count = unsafe { crate::io::chaos_fs_read(CONFIG.as_ptr(), &mut byte, 1) };
    (count == 1 && byte <= 1).then_some(byte)
}

/// Single-byte preference through a staged rename so a power loss cannot leave
/// a half-written switch value behind.
#[cfg(not(chaos_lvgl8))]
fn save(value: u8) -> bool {
    const WRITE: i32 = platform::O_WRONLY
        | platform::O_CREAT
        | platform::O_TRUNC
        | crate::generated_symbols::FS_O_NOFOLLOW;
    unsafe {
        let fd = platform::fs_open(CONFIG_STAGE.as_ptr(), WRITE, 0o600);
        if fd < 0 {
            return false;
        }
        let wrote = crate::io::fs_write_all(fd, &[value]);
        platform::fs_close(fd) == 0
            && wrote
            && platform::native_modules::rename_path(CONFIG_STAGE, CONFIG)
    }
}
