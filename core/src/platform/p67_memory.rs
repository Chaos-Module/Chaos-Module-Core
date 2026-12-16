// SPDX-License-Identifier: Apache-2.0
fn within(p: u32, n: u32, start: u32, end: u32) -> bool {
    p >= start && p.checked_add(n).is_some_and(|last| last <= end)
}
pub(super) fn ram(p: u32, n: u32) -> bool {
    // P67 has 32 MiB PSRAM. Heap objects and native lv_anim_t instances use
    // the data alias, while 0x1c.. is the separate executable alias.
    within(p, n, 0x20000000, 0x20160000)
        || within(p, n, 0x3c000000, 0x3e000000)
        || within(p, n, 0x38000000, 0x3a000000)
}
pub(super) fn readable(p: u32, n: u32) -> bool {
    ram(p, n)
        || within(p, n, 0x00200000, 0x00360000)
        || within(p, n, 0x1c000000, 0x1e000000)
        || within(
            p,
            n,
            0x0c0c0000,
            0x0c0c0000 + crate::generated_identity::AP_SIZE_BYTES,
        )
        || within(
            p,
            n,
            0x2c0c0000,
            0x2c0c0000 + crate::generated_identity::AP_SIZE_BYTES,
        )
}
pub(super) unsafe fn word(p: u32, o: u32) -> u32 {
    ((p + o) as *const u32).read_volatile()
}
pub(super) unsafe fn half(p: u32, o: u32) -> u32 {
    ((p + o) as *const u16).read_volatile() as u32
}
pub(super) unsafe fn put(p: u32, o: u32, v: u32) {
    ((p + o) as *mut u32).write_volatile(v)
}
