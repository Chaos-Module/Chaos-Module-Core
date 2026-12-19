// SPDX-License-Identifier: Apache-2.0
//! P65 .031 UI-thread services. Query the live device tree on each use.
use crate::{generated_symbols::SYMBOLS, platform};
use core::{ffi::c_void, mem::transmute, ptr};

pub(crate) use super::framebuffer::{ioctl, power};
#[path = "p67_display/cursor.rs"]
pub(crate) mod cursor;

fn data_range(p: usize, size: usize) -> bool {
    platform::live_record(p as u32, size as u32)
}

pub(crate) unsafe fn layer() -> *mut c_void {
    let default: unsafe extern "C" fn() -> u32 = transmute(SYMBOLS.display_get_default);
    let system: unsafe extern "C" fn(u32) -> u32 = transmute(SYMBOLS.system_layer);
    let display = default();
    if platform::live_record(display, 0x2c8) {
        let root = system(display);
        if platform::live_record(root, 0x34) {
            return root as _;
        }
    }
    ptr::null_mut()
}

pub(crate) unsafe fn top_page() -> u32 {
    let manager = SYMBOLS.activity_manager as *const u16;
    let groups = manager.read_volatile();
    let pages = manager.add(1).read_volatile();
    if groups == 0 || groups > pages || pages > 256 {
        return 0;
    }
    let lookup: unsafe extern "C" fn(usize, u32) -> u32 = transmute(SYMBOLS.activity_lookup_page);
    let page = lookup(SYMBOLS.activity_manager, u32::from(pages - 1));
    if platform::live_record(page, 0x34) {
        page
    } else {
        0
    }
}

/// Compare only. Never retain a borrowed activity, view or list node.
pub(crate) unsafe fn cursor_page() -> [u32; 4] {
    let page = top_page();
    if page == 0 {
        return [0; 4];
    }
    let ids = ((page + 20) as *const u32).read_volatile();
    let view = ((page + 48) as *const u32).read_volatile();
    let tail = ((SYMBOLS.activity_manager + 12) as *const u32).read_volatile();
    [page, ids, view, tail]
}

pub(crate) mod home {
    use super::*;
    pub(crate) unsafe fn listen(
        p: u32,
        callback: unsafe extern "C" fn(*mut c_void),
        event: u32,
    ) -> bool {
        platform::subscribe(p as _, callback as *const () as _, event, ptr::null_mut())
    }
}
