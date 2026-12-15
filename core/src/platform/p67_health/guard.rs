// SPDX-License-Identifier: Apache-2.0
//! UI-owner memory snapshots only. No allocation, I/O or callbacks while
//! inspecting the bounded view registry and its aligned fields.
use crate::generated_symbols::SYMBOLS as S;
use core::mem::transmute;

#[cfg(not(chaos_p67_v4))]
pub(super) fn critical<T>(f: impl FnOnce() -> Result<T, i32>) -> Result<T, i32> {
    unsafe {
        let lock: unsafe extern "C" fn() -> i32 = transmute(S.nuttx_sched_lock);
        let unlock: unsafe extern "C" fn() -> i32 = transmute(S.nuttx_sched_unlock);
        if lock() != 0 {
            return Err(-16);
        }
        let result = f();
        unlock();
        result
    }
}

#[cfg(chaos_p67_v4)]
#[inline(always)]
fn priority() -> u32 {
    let value: u32;
    unsafe {
        core::arch::asm!("mrs {}, BASEPRI", out(reg) value, options(nostack, preserves_flags));
    }
    value
}

#[cfg(chaos_p67_v4)]
pub(super) fn critical<T>(f: impl FnOnce() -> Result<T, i32>) -> Result<T, i32> {
    // Admission requires the normal foreground task, outside an interrupt
    // or another critical section. The v4 scheduler has no callable pair
    // equivalent to the .043 sched_lock / sched_unlock wrappers.
    let exception: u32;
    unsafe {
        core::arch::asm!("mrs {}, IPSR", out(reg) exception, options(nostack, preserves_flags));
    }
    if exception != 0 || priority() != 0 {
        return Err(-16);
    }
    unsafe {
        let enter: unsafe extern "C" fn() -> u32 = transmute(S.fitness_guard_enter);
        let leave: unsafe extern "C" fn(u32) = transmute(S.fitness_guard_leave);
        let saved = enter();
        let result = if saved == 0 && priority() == 0x80 {
            f()
        } else {
            Err(-16)
        };
        leave(saved);
        result
    }
}
