// SPDX-License-Identifier: Apache-2.0
//! The target setter accepts zero as a real mask. Read the byte separately.
use crate::generated_symbols::SYMBOLS;

#[cfg(not(chaos_n67_scoped_files))]
pub(crate) unsafe fn current() -> u8 {
    core::ptr::read_volatile(SYMBOLS.syslog_mask as *const u8)
}

#[cfg(not(chaos_n67_scoped_files))]
pub(crate) unsafe fn apply(mask: u8) {
    let exchange: unsafe extern "C" fn(i32) -> i32 =
        core::mem::transmute(SYMBOLS.syslog_exchange);
    exchange(i32::from(mask));
}

// N67's stock setlogmask handler stores the public-letter mask directly in
// this byte. GDB at 0x0C0FBA00 showed setlogmask d changing 0x7f to 0xff.
#[cfg(chaos_n67_scoped_files)]
pub(crate) unsafe fn current() -> u8 {
    core::ptr::read_volatile(SYMBOLS.syslog_mask as *const u8)
}

#[cfg(chaos_n67_scoped_files)]
pub(crate) unsafe fn apply(mask: u8) {
    core::ptr::write_volatile(SYMBOLS.syslog_mask as *mut u8, mask);
}
