// SPDX-License-Identifier: Apache-2.0
//! One independent subscriber while a foreground owner has requested it.
//! An off-body record in a batch invalidates the observation immediately.
use crate::generated_symbols::SYMBOLS as S;
use core::mem::transmute;

pub(super) struct Watch(i32);
impl Watch {
    pub(super) unsafe fn begin() -> Result<Self, i32> {
        let open: unsafe extern "C" fn(usize, i32) -> i32 = transmute(S.wear_open);
        let fd = open(S.wear_topic, 0);
        if fd < 0 {
            return Err(-5);
        }
        let watch = Self(fd);
        if !watch.drain(true) {
            return Err(-11);
        }
        Ok(watch)
    }
    pub(super) unsafe fn drain(&self, initial: bool) -> bool {
        let check: unsafe extern "C" fn(i32, *mut u8) -> i32 = transmute(S.wear_check);
        #[cfg(chaos_n67)]
        let read: unsafe extern "C" fn(i32, *mut u8, u32) -> i32 = transmute(S.nuttx_read);
        #[cfg(not(chaos_n67))]
        let read: unsafe extern "C" fn(i32, *mut u8, u32) -> i32 = transmute(S.wear_read);
        #[cfg(chaos_n67)]
        let state = || if (S.wear_cached as *const u8).read_volatile() == 1 { 2 } else { 0 };
        #[cfg(not(chaos_n67))]
        let state: unsafe extern "C" fn() -> u32 = transmute(S.wear_current);
        // One normalized byte alone can miss two transitions in the same
        // notification batch. Require a complete first sample as well.
        if state() != 2 {
            return false;
        }
        for i in 0..8 {
            let mut updated = 0u8;
            if check(self.0, &mut updated) < 0 || updated > 1 {
                return false;
            }
            if updated == 0 {
                return (!initial || i != 0) && state() == 2;
            }
            let mut raw = [0u64; 2];
            if read(self.0, raw.as_mut_ptr().cast(), 16) != 16 || (raw[1] as u8) != 1 {
                return false;
            }
        }
        // Do not turn an unbounded backlog into a successful observation.
        false
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            #[cfg(chaos_n67)]
            let close: unsafe extern "C" fn(i32) -> i32 = transmute(S.nuttx_close);
            #[cfg(not(chaos_n67))]
            let close: unsafe extern "C" fn(i32) -> i32 = transmute(S.wear_close);
            close(self.0);
        }
    }
}
