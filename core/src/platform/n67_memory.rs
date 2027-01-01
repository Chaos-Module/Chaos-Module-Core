// SPDX-License-Identifier: Apache-2.0
//! N67 .190 data slots, UI heap and XIP aliases. Never use an executable
//! alias for a mutable registry node.
use crate::generated_identity::AP_SIZE_BYTES;
fn within(p: u32, n: u32, start: u32, end: u32) -> bool {
    p >= start && p.checked_add(n).is_some_and(|last| last <= end)
}
pub(super) fn ram(p: u32, n: u32) -> bool {
    within(p, n, 0x20096648, 0x200f0adc) || within(p, n, 0x3cf7e080, 0x3dff0000)
}
pub(super) fn readable(p: u32, n: u32) -> bool {
    ram(p, n)
        || within(p, n, 0x0c080000, 0x0c080000 + AP_SIZE_BYTES)
        || within(p, n, 0x2c080000, 0x2c080000 + AP_SIZE_BYTES)
}
pub(super) unsafe fn word(p: u32, offset: u32) -> u32 {
    ((p + offset) as *const u32).read_volatile()
}
pub(super) unsafe fn half(p: u32, offset: u32) -> u32 {
    ((p + offset) as *const u16).read_volatile() as u32
}
