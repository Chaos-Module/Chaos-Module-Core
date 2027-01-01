// SPDX-License-Identifier: Apache-2.0
//! N67 .190 page ownership. Requests remain on the firmware UI task.
use super::{live_record, p67_memory::word};
use crate::generated_symbols::SYMBOLS as S;
use core::{mem::transmute, ptr};

pub(crate) unsafe fn top_page() -> u32 {
    let manager = S.activity_manager as u32;
    let state = word(manager, 0);
    let pages = state >> 16;
    if state as u16 == 0 || u32::from(state as u16) > pages || pages > 256 {
        return 0;
    }
    let get: unsafe extern "C" fn(i32) -> u32 = transmute(S.activity_lookup_page);
    let page = get(-1);
    if live_record(page, 112) {
        page
    } else {
        0
    }
}
pub(crate) unsafe fn current_ids() -> u32 {
    let page = top_page();
    if page == 0 {
        0
    } else {
        word(page, 20)
    }
}
pub(crate) unsafe fn activity_instance(ids: u32) -> Option<[u32; 3]> {
    let manager = S.activity_manager as u32;
    let page = top_page();
    if page == 0 || word(page, 20) != ids || word(manager, 4) != 48 {
        return None;
    }
    let tail = word(manager, 12);
    if !live_record(tail, 56) || word(tail, 8) != manager || word(tail, 52) != 0 {
        return None;
    }
    let child = word(tail, 20);
    if !live_record(child, 4) || word(child, 0) != page {
        return None;
    }
    Some([tail, child, word(tail, 32)])
}

static mut SAVED: u32 = 0;
static mut ROUTES: [u32; 15] = [0; 15];
unsafe extern "C" fn present(id: u32, arg: u32, input: u32, output: u32) {
    if !super::p67_apps::access::intercept(id) {
        let show: unsafe extern "C" fn(u32, u32, u32, u32) = transmute(S.transition_show);
        show(id, arg, input, output);
    }
}
pub(crate) unsafe fn observe_routes(enable: bool) -> i32 {
    let slot = S.transition_table_slot as *mut u32;
    let table = ptr::addr_of_mut!(ROUTES) as u32;
    let current = slot.read_volatile();
    if SAVED != 0 {
        if current != table {
            return -16;
        }
        if !enable {
            let ours = present as *const () as u32;
            if ROUTES[6] != ours {
                return -16;
            }
            if (0..15).all(|i| {
                word(SAVED, i * 4) == word(S.transition_stock as u32, i * 4)
                    && (i == 6 || word(table, i * 4) == word(SAVED, i * 4))
            }) {
                slot.write_volatile(SAVED);
                SAVED = 0;
            } else {
                return -16;
            }
        }
        return 0;
    }
    if !enable {
        return 0;
    }
    if !live_record(current, 60) || word(current, 24) != S.transition_show as u32 {
        return -95;
    }
    for i in 0..15 {
        let target = word(current, i * 4);
        if target != word(S.transition_stock as u32, i * 4) {
            return -95;
        }
        ROUTES[i as usize] = target;
    }
    ROUTES[6] = present as *const () as u32;
    SAVED = current;
    core::arch::asm!("dmb", options(nostack, preserves_flags));
    slot.write_volatile(table);
    0
}
pub(crate) unsafe fn foreground_resource_root() -> u32 {
    let page = top_page();
    if page != 0 {
        let root = word(page, 44);
        if live_record(root, 36) {
            return root;
        }
    }
    0
}
