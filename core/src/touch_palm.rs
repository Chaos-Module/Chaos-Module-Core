//! Screen touch-palm ("遮盖熄屏") switch shared with Cube modules.
//!
//! Core retains a migration-compatible preference file. P67 refreshes its RAM
//! setting; N67 uses the native configured palm setter and persist property.
//! Effective double-click/slide-up wake flags must never be used as palm state.

use crate::platform;
use core::sync::atomic::{AtomicU8, Ordering};

/// 0 = nothing to write, otherwise the pending value plus one.
static PENDING: AtomicU8 = AtomicU8::new(0);

const CONFIG: &[u8] = b"/data/chaos/disable-touch-palm.cfg\0";
const CONFIG_STAGE: &[u8] = b"/data/chaos/disable-touch-palm.cfg.tmp\0";

/// 1 = the user disabled palm rejection (关闭遮盖熄屏), 0 = firmware default.
pub(crate) fn get() -> i32 {
    unsafe {
        let palm = core::ptr::read_volatile(
            crate::generated_symbols::SYMBOLS.screen_touch_palm as *const u8,
        );
        (palm == 0) as i32
    }
}

/// Apply and persist the switch. 0 = applied; the preference file is written
/// by the Core worker on its next pass. Negative = rejected.
pub(crate) fn set(value: u32) -> i32 {
    if value > 1 {
        return -22;
    }
    #[cfg(all(feature = "cube-intake", chaos_target_generated))]
    {
        if !crate::agreement::accepted() { return -13; }
        remember_original();
        SAVED.store(value as u8 + 1, Ordering::Release);
    }
    apply(value == 1);
    PENDING.store(value as u8 + 1, Ordering::Release);
    0
}

/// Persist the last switch value. Runs on the Core worker: the UI owner must
/// not open files, and a failed write stays pending for the next pass.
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
/// A missing preference leaves the firmware default untouched.
pub(crate) fn restore() {
    let value = read();
    #[cfg(all(feature = "cube-intake", chaos_target_generated))]
    {
        SAVED.store(value.map_or(0, |v| v + 1), Ordering::Release);
        sync_consent();
    }
    #[cfg(not(all(feature = "cube-intake", chaos_target_generated)))]
    if let Some(value) = value {
        apply(value == 1);
    }
}

// These values use the same encoding as PENDING. Only the UI owner changes
// the firmware setting. Rolling it back must never enqueue a preference write.
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
static SAVED: AtomicU8 = AtomicU8::new(0);
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
static ORIGINAL: AtomicU8 = AtomicU8::new(0);

#[cfg(all(feature = "cube-intake", chaos_target_generated))]
fn remember_original() {
    if ORIGINAL.load(Ordering::Acquire) == 0 {
        ORIGINAL.store(get() as u8 + 1, Ordering::Release);
    }
}

#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub(crate) fn sync_consent() {
    if crate::agreement::accepted() {
        let saved = SAVED.load(Ordering::Acquire);
        if saved != 0 && ORIGINAL.load(Ordering::Acquire) == 0 {
            remember_original();
            apply(saved == 2);
        }
    } else if crate::agreement::stopping() || crate::agreement::required() {
        let original = ORIGINAL.swap(0, Ordering::AcqRel);
        if original != 0 {
            apply(original == 2);
        }
    }
}

#[cfg(not(chaos_lvgl8))]
fn apply(disable: bool) {
    unsafe {
        core::ptr::write_volatile(
            crate::generated_symbols::SYMBOLS.screen_touch_palm as *mut u8,
            (!disable) as u8,
        );
        let address = crate::generated_symbols::SYMBOLS.screen_touch_palm_refresh;
        #[cfg(any(chaos_p67_v4, chaos_p65))]
        {
            // The new service recomputes the four touch flags only for R0 != 0.
            let refresh: unsafe extern "C" fn(u32) = core::mem::transmute(address);
            refresh(1);
        }
        #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
        {
            let refresh: unsafe extern "C" fn() = core::mem::transmute(address);
            refresh();
        }
    }
}

/// N67's native setter owns configured palm and its firmware persist property.
/// Recompute even on an unchanged palm value to restore effective wake flags
/// corrupted by older Core versions, using the user's configured wake settings.
#[cfg(chaos_lvgl8)]
fn apply(disable: bool) {
    unsafe {
        let set: unsafe extern "C" fn(u8) = core::mem::transmute(
            crate::generated_symbols::SYMBOLS.screen_touch_palm_set as usize,
        );
        let refresh: unsafe extern "C" fn(u8) = core::mem::transmute(
            crate::generated_symbols::SYMBOLS.screen_touch_palm_refresh as usize,
        );
        set((!disable) as u8);
        refresh(1);
    }
}

/// Only a complete, single-byte preference may override the firmware state.
fn read() -> Option<u8> {
    let mut bytes = [0u8; 2];
    let count = unsafe {
        crate::io::chaos_fs_read(CONFIG.as_ptr(), bytes.as_mut_ptr(), bytes.len() as u32)
    };
    (count == 1 && bytes[0] <= 1).then_some(bytes[0])
}

/// Single-byte preference through a staged rename so a power loss cannot leave
/// a half-written switch value behind.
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
