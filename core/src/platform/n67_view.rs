// SPDX-License-Identifier: Apache-2.0
//! Borrow only a live LVGL8 subtree. The spec attribute and child vector
//! are optional and can be replaced on every create/delete.
use super::{
    live_record,
    p67_memory::{half, word},
};
pub(crate) unsafe fn is(p: u32, class: u32) -> bool {
    live_record(p, 36) && word(p, 0) == class
}
pub(crate) unsafe fn count(p: u32) -> u32 {
    if !live_record(p, 36) {
        return 0;
    }
    let s = word(p, 8);
    if !live_record(s, 8) {
        return 0;
    }
    let n = half(s, 4);
    if n <= 256 && live_record(word(s, 0), 4 * n) {
        n
    } else {
        0
    }
}
pub(crate) unsafe fn child(p: u32, i: u32) -> u32 {
    if i >= count(p) {
        return 0;
    }
    let c = word(word(word(p, 8), 0), i * 4);
    if live_record(c, 36) && word(c, 4) == p {
        c
    } else {
        0
    }
}
pub(crate) unsafe fn coord(p: u32, i: u32) -> i32 {
    half(p, 20 + 2 * i) as i16 as i32
}
pub(crate) unsafe fn unlisten(p: u32, f: unsafe extern "C" fn(*mut core::ffi::c_void)) {
    let remove: unsafe extern "C" fn(u32, unsafe extern "C" fn(*mut core::ffi::c_void)) -> bool =
        core::mem::transmute(crate::generated_symbols::SYMBOLS.remove_event);
    remove(p, f);
}
