// SPDX-License-Identifier: Apache-2.0
//! Only the .031 PSRAM data window contains borrowed UI objects.
use crate::generated_identity::AP_SIZE_BYTES;

fn within(p: u32, n: u32, start: u32, size: u32) -> bool {
    p >= start && p.checked_add(n).is_some_and(|end| end <= start + size)
}
pub(super) fn ram(p: u32, n: u32) -> bool {
    within(p, n, 0x3c000000, 0x02000000)
}
pub(super) fn readable(p: u32, n: u32) -> bool {
    ram(p, n)
        || within(p, n, 0x00300000, 0x100000)
        || within(p, n, 0x1c000000, 0x3d20c0)
        || within(p, n, 0x0c0c0000, AP_SIZE_BYTES)
        || within(p, n, 0x2c0c0000, AP_SIZE_BYTES)
}
pub(super) unsafe fn word(p: u32, offset: u32) -> u32 {
    ((p + offset) as *const u32).read_volatile()
}
pub(super) unsafe fn half(p: u32, offset: u32) -> u32 {
    ((p + offset) as *const u16).read_volatile() as u32
}
pub(super) unsafe fn put(p: u32, offset: u32, value: u32) {
    ((p + offset) as *mut u32).write_volatile(value)
}
