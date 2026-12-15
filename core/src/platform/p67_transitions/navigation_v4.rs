// SPDX-License-Identifier: Apache-2.0
//! P67 v4 QuickApp page lookup and desktop launch on the UI thread.
use super::memory::{half, ram, readable, word};
use super::{on_show, patch, timer, OWNER};
use crate::generated_symbols::SYMBOLS as S;
use core::{
    mem::transmute,
    sync::atomic::{AtomicU32, Ordering},
};

pub(super) const PAGE_BYTES: u32 = 168;
pub(super) const OFFSETS: [u32; 4] = [0x54, 0x5c, 0x68, 0x70];
pub(super) const CREATE: u32 = S.transition_create as u32;
pub(super) const FOREGROUND: u32 = S.transition_resume as u32;
pub(super) const HIDE: u32 = S.transition_pause as u32;
pub(super) const DESTROY: u32 = S.transition_destroy as u32;

const REGISTRY: u32 = S.theme_registry as u32;
const MANAGER: u32 = S.transition_manager as u32;
const ACTIONS: u32 = S.transition_actions as u32;
const SHOW: u32 = S.transition_show as u32;

unsafe fn registry_ready() -> bool {
    let ops = word(REGISTRY, 28);
    ops & 3 == 0 && readable(ops, 84) && word(ops, 80) == S.transition_lookup as u32
}

unsafe fn visit(mut handle: impl FnMut(u32, u32, u32) -> bool) {
    let head = word(REGISTRY, 0);
    if head & 3 != 0 || !ram(head, 8) {
        return;
    }
    let mut node = word(head, 4);
    for _ in 0..256 {
        if node == head || node & 3 != 0 || !ram(node, 84) {
            break;
        }
        let id = half(node, 20);
        if (256..0xffff).contains(&id) && handle(node, id, page(node, id)) {
            break;
        }
        node = word(node, 4);
    }
}

unsafe fn page(node: u32, id: u32) -> u32 {
    let pages = word(node, 60);
    if word(node, 12) == 0 || pages & 3 != 0 || !ram(pages, 12) || half(pages, 0) == 0 {
        return 0;
    }
    let first = word(pages, 8);
    if first & 3 == 0
        && ram(first, PAGE_BYTES)
        && word(first, 0) == S.transition_page_ops as u32
        && word(first, 20) == id << 16
    {
        first
    } else {
        0
    }
}

/// Bound the traversal before calling the native lookup. Do not consult a
/// saved page after the app has been removed or its page list replaced.
unsafe fn find(id: u32) -> (u32, u32) {
    if !registry_ready() {
        return (0, 0);
    }
    let mut found = (0, 0);
    visit(|node, candidate, page| {
        if candidate != id {
            return false;
        }
        if page != 0 {
            let lookup: unsafe extern "C" fn(u16) -> u32 = transmute(S.transition_lookup);
            if lookup(id as u16) == page {
                found = (node, page);
            }
        }
        true
    });
    found
}

pub(super) unsafe fn record(id: u32) -> u32 {
    find(id).1
}

pub(super) unsafe fn icon(id: u32) -> u32 {
    let node = find(id).0;
    if node == 0 {
        0
    } else {
        word(node, 16)
    }
}

unsafe fn origin() -> u8 {
    (S.transition_origin as *const u8).read_volatile()
}

pub(super) unsafe fn desktop() -> bool {
    origin() == 1
}

pub(super) unsafe fn show(id: u16, arg: u32, input: u32, output: u32) {
    let native: unsafe extern "C" fn(u16, u32, u32, u32) = transmute(S.transition_show);
    native(id, arg, input, output);
}

pub(super) unsafe fn replay(id: u32, input: u32, output: u32) {
    // The original dispatcher has already restored the default origin. A
    // pending desktop launch can also finish during another synchronous show.
    let previous = origin();
    let set: unsafe extern "C" fn(u8) = transmute(S.transition_origin_set);
    set(1);
    show(id as u16, 0, input, output);
    set(previous);
}

unsafe fn slot() -> &'static AtomicU32 {
    &*((ACTIONS + 0x34) as *const AtomicU32)
}

unsafe fn available() -> bool {
    word(MANAGER, 0) == S.transition_page_ops as u32
        && word(MANAGER, 4) == ACTIONS
        && word(ACTIONS, 0x74) == S.page_current as u32
        && registry_ready()
}

pub(super) unsafe fn enable() -> i32 {
    if !available() {
        return -95;
    }
    let wrapper = on_show as *const () as u32;
    if OWNER != 0 {
        return if slot().load(Ordering::Acquire) == wrapper {
            0
        } else {
            -16
        };
    }
    if slot().load(Ordering::Acquire) != SHOW {
        return -16;
    }
    if !timer() {
        return -12;
    }
    // v4 owns a mutable navigation table. Never snapshot or overwrite the
    // other entries, which may change during the lifetime of this service.
    if !available()
        || slot()
            .compare_exchange(SHOW, wrapper, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return -16;
    }
    0
}

pub(super) unsafe fn disable() {
    let _ = slot().compare_exchange(
        on_show as *const () as u32,
        SHOW,
        Ordering::AcqRel,
        Ordering::Acquire,
    );
    visit(|_, _, page| {
        if page != 0 {
            patch(page, true);
        }
        false
    });
}
