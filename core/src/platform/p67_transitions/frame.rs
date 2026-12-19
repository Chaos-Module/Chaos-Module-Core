// SPDX-License-Identifier: Apache-2.0
//! LVGL frame and snapshot ownership on the UI thread.
use super::memory::ram;
#[cfg(not(chaos_p65))]
use super::memory::word;
use crate::generated_symbols::SYMBOLS as S;
use core::mem::transmute;

pub(super) unsafe fn display() -> u32 {
    let f: unsafe extern "C" fn() -> u32 = transmute(S.display_get_default);
    f()
}

#[cfg(chaos_p65)]
pub(crate) use crate::platform::watch_display::frame_idle;
#[cfg(not(chaos_p65))]
pub(crate) unsafe fn frame_idle() -> bool {
    let display = display();
    let rendering = if cfg!(chaos_p67_v4) { 4 } else { 2 };
    if display & 3 != 0
        || !ram(display, 684)
        || ((display + 58) as *const u8).read_volatile() & rendering != 0
    {
        return false;
    }
    let mut layer = word(display, 680);
    for _ in 0..16 {
        if layer == 0 {
            return true;
        }
        if layer & 3 != 0 || !ram(layer, 120) || word(layer, 100) != 0 {
            return false;
        }
        layer = word(layer, 108);
    }
    false
}

#[cfg(any(chaos_p67_v4, chaos_p65))]
const PM: (usize, usize, usize, usize) = (
    S.transition_pm_stay,
    S.transition_pm_relax,
    S.transition_frame_finish,
    S.transition_snapshot_lock,
);
#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
const PM: (usize, usize, usize, usize) = (0x0c1a78f1, 0x0c1a79b5, 0x0c187bb1, 0x200eb538);

pub(crate) unsafe fn frame_fence() -> bool {
    if !frame_idle() {
        return false;
    }
    let stay: unsafe extern "C" fn(usize) = transmute(PM.0);
    let relax: unsafe extern "C" fn(usize) = transmute(PM.1);
    let fence: unsafe extern "C" fn() -> i32 = transmute(PM.2);
    stay(PM.3);
    let result = fence();
    core::arch::asm!("dsb", "isb", options(nostack, preserves_flags));
    relax(PM.3);
    result == 0 && frame_idle()
}

#[cfg(any(chaos_p67_v4, chaos_p65))]
const BUFFERS: (usize, usize, usize, usize) = (
    S.transition_top_layer,
    S.transition_buffer_create,
    S.transition_snapshot,
    S.transition_buffer_destroy,
);
#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
const BUFFERS: (usize, usize, usize, usize) = (0x0cac0219, 0x0c587f39, 0x0cac0879, 0x0cac0db9);

pub(super) unsafe fn top() -> u32 {
    let d = display();
    if d & 3 != 0
        || !ram(
            d,
            if cfg!(any(chaos_p67_v4, chaos_p65)) {
                0x2cc
            } else {
                4
            },
        )
    {
        return 0;
    }
    let top: unsafe extern "C" fn(u32) -> u32 = transmute(BUFFERS.0);
    top(d)
}

pub(super) unsafe fn allocate() -> u32 {
    let alloc: unsafe extern "C" fn(u32, u32, u32, u32) -> u32 = transmute(BUFFERS.1);
    #[cfg(chaos_p65)]
    let size = (432, 514);
    #[cfg(not(chaos_p65))]
    let size = (336, 480);
    alloc(size.0, size.1, 15, 0)
}

pub(super) unsafe fn capture(root: u32, snapshot: u32) -> bool {
    let take: unsafe extern "C" fn(u32, u32, u32) -> i32 = transmute(BUFFERS.2);
    take(root, 15, snapshot) == 1
}

pub(super) unsafe fn release(snapshot: u32) {
    let drop_cache: unsafe extern "C" fn(u32) = transmute(S.image_cache_drop);
    let destroy: unsafe extern "C" fn(u32) = transmute(BUFFERS.3);
    drop_cache(snapshot);
    destroy(snapshot);
}
