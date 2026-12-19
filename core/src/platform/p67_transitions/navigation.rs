// SPDX-License-Identifier: Apache-2.0
//! LVGL 9 v3 routing. Validate the navigation table against immutable AP data.
use super::memory::{half, put, ram, readable, word};
use super::{on_show, patch, timer};
use core::{mem::transmute, ptr};

#[cfg(not(chaos_p65))]
mod layout {
    pub(super) const REGISTRY: u32 = 0x200eb640;
    pub(super) const TABLE_SLOT: u32 = 0x200eb688;
    pub(super) const TABLE_STOCK: u32 = 0x2cde7d18;
    pub(super) const SHOW: u32 = 0x0ca6cc99;
    pub(super) const CREATE: u32 = 0x0c547699;
    pub(super) const FOREGROUND: u32 = 0x0c547765;
    pub(super) const HIDE: u32 = 0x0c5475f9;
    pub(super) const DESTROY: u32 = 0x0c54751d;
}
#[cfg(chaos_p65)]
mod layout {
    use crate::generated_symbols::SYMBOLS as S;
    pub(super) const REGISTRY: u32 = S.theme_registry as u32;
    pub(super) const TABLE_SLOT: u32 = S.transition_table_slot as u32;
    // The live table is writable on .031. Compare every word against
    // its immutable startup source, including the intentionally null slot.
    pub(super) const TABLE_STOCK: u32 = 0x2c0efdc4 + (S.transition_table as u32 - 0x3c000000);
    pub(super) const SHOW: u32 = S.transition_show as u32;
    pub(super) const CREATE: u32 = S.transition_create as u32;
    pub(super) const FOREGROUND: u32 = S.transition_foreground as u32;
    pub(super) const HIDE: u32 = S.transition_hide as u32;
    pub(super) const DESTROY: u32 = S.transition_destroy as u32;
}
use layout::{REGISTRY, SHOW, TABLE_SLOT, TABLE_STOCK};
pub(super) const CREATE: u32 = layout::CREATE;
pub(super) const FOREGROUND: u32 = layout::FOREGROUND;
pub(super) const HIDE: u32 = layout::HIDE;
pub(super) const DESTROY: u32 = layout::DESTROY;
static mut ORIGINAL: u32 = 0;
static mut TABLE: [u32; 15] = [0; 15];

pub(super) const OFFSETS: [u32; 4] = [0x4c, 0x50, 0x5c, 0x64];
pub(super) const PAGE_BYTES: u32 = if cfg!(chaos_p65) { 0x74 } else { 0x68 };

pub(super) unsafe fn record(id: u32) -> u32 {
    let table = word(REGISTRY, 0x18);
    if table & 3 != 0 || !readable(table, 0x50) {
        return 0;
    }
    let address = word(table, 0x4c);
    if address & 1 == 0 || !readable(address, 2) {
        return 0;
    }
    #[cfg(chaos_p65)]
    if table != crate::generated_symbols::SYMBOLS.transition_registry_api as u32
        || address != crate::generated_symbols::SYMBOLS.transition_page as u32
    {
        return 0;
    }
    let lookup: unsafe extern "C" fn(u32) -> u32 = transmute(address as usize);
    let app = lookup(id);
    if app & 3 == 0 && ram(app, PAGE_BYTES) && half(app, 0x16) == id {
        app
    } else {
        0
    }
}

pub(super) unsafe fn icon(id: u32) -> u32 {
    let node = crate::platform::app_lookup(id) as u32;
    if node & 3 == 0 && ram(node, 16) {
        word(node, 12)
    } else {
        0
    }
}
pub(super) unsafe fn desktop() -> bool {
    true
}

pub(super) unsafe fn show(id: u32, arg: u32, input: u32, output: u32) -> u32 {
    let stock: unsafe extern "C" fn(u32, u32, u32, u32) -> u32 = transmute(SHOW as usize);
    stock(id, arg, input, output)
}
pub(super) unsafe fn replay(id: u32, input: u32, output: u32) {
    show(id, 0, input, output);
}

pub(super) unsafe fn restore_pages() {
    // Enumerate live descriptors, never dereference a cached freed pointer.
    let head = word(REGISTRY, 0);
    if ram(head, 8) {
        let mut node = word(head, 4);
        for _ in 0..256 {
            if node == head || !ram(node, 0x12) {
                break;
            }
            let id = half(node, 0x10);
            if id > 255 {
                let app = record(id);
                if app != 0 {
                    patch(app, true);
                }
            }
            node = word(node, 4);
        }
    }
}
pub(super) unsafe fn disable() {
    restore_pages();
    if word(TABLE_SLOT, 0) == ptr::addr_of!(TABLE) as u32 {
        let unchanged = (0..15).all(|i| {
            let expected = if i == 6 {
                on_show as *const () as u32
            } else {
                word(TABLE_STOCK, i as u32 * 4)
            };
            TABLE[i] == expected
        });
        if unchanged {
            put(TABLE_SLOT, 0, ORIGINAL);
        } else if TABLE[6] == on_show as *const () as u32 {
            // A third party edited our copied table in place. Keep those
            // entries and restore only the show slot we own.
            TABLE[6] = SHOW;
        }
    }
    ORIGINAL = 0;
}
pub(super) unsafe fn enable() -> i32 {
    if !timer() {
        return -12;
    }
    observe()
}
pub(super) unsafe fn observe() -> i32 {
    if ORIGINAL == 0 {
        let current = word(TABLE_SLOT, 0);
        if current & 3 != 0 || !readable(current, 60) {
            return -95;
        }
        for i in 0..15 {
            if word(current, i * 4) != word(TABLE_STOCK, i * 4) {
                return -95;
            }
        }
        for i in 0..15 {
            TABLE[i] = word(current, i as u32 * 4);
        }
        TABLE[6] = on_show as *const () as u32;
        ORIGINAL = current;
        core::arch::asm!("dmb", options(nostack, preserves_flags));
        put(TABLE_SLOT, 0, ptr::addr_of!(TABLE) as u32);
    } else if word(TABLE_SLOT, 0) != ptr::addr_of!(TABLE) as u32 {
        return -16;
    }
    0
}
