// SPDX-License-Identifier: Apache-2.0
//! FloatingDot temporary vibration toggle, on the UI owner only.
use crate::generated_symbols::SYMBOLS;
use core::mem;

#[cfg(chaos_p67_v4)]
pub(crate) unsafe fn toggle_mute() -> i32 {
    use core::sync::atomic::{AtomicU8, Ordering};
    // Only mute the playback cache. A native settings refresh or reboot
    // takes precedence, exactly as an explicit user-requested restore does.
    // Never send the persistent set-disable command.
    let slot = SYMBOLS.vibration_runtime_disabled as *mut u8;
    let cache = AtomicU8::from_ptr(slot);
    match cache.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => 0,
        Err(1) => {
            // Use the same output pointer as the firmware settings getter.
            // A failed query leaves the runtime gate closed. Do not force
            // playback on if the system itself has disabled vibration.
            let query: unsafe extern "C" fn(*mut u8) -> i32 =
                mem::transmute(SYMBOLS.vibration_query_disabled);
            let result = query(slot);
            if result < 0 {
                result
            } else if cache.load(Ordering::Acquire) == 0 {
                0
            } else {
                -95
            }
        }
        Err(_) => -95,
    }
}

#[cfg(not(chaos_p67_v4))]
pub(crate) unsafe fn toggle_mute() -> i32 {
    let get: unsafe extern "C" fn() -> u32 = mem::transmute(SYMBOLS.mute_get);
    let set: unsafe extern "C" fn(u32) = mem::transmute(SYMBOLS.mute_set);
    let old = get();
    if old > 1 {
        return -95;
    }
    set(old ^ 1);
    if get() == old ^ 1 {
        0
    } else {
        -5
    }
}
