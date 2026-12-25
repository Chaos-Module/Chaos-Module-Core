// SPDX-License-Identifier: Apache-2.0
//! Read the current page on each UI callback. Never retain the native view.
use super::memory::{half, ram, word};
#[cfg(chaos_p67_v4)]
use crate::generated_symbols::SYMBOLS as S;
#[cfg(chaos_p65)]
pub(super) use crate::platform::watch_display::top_page;
#[cfg(not(chaos_p65))]
use core::mem::transmute;

#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
const MANAGER: u32 = 0x2013ede4;
#[cfg(chaos_p65)]
const MANAGER: u32 = crate::generated_symbols::SYMBOLS.activity_manager as u32;

/// The original .043 activity may discard its LVGL tree on pause. Match
/// both tail nodes and their stamp, never dereference a stored address.
#[cfg(any(chaos_application_service, chaos_p65))]
pub(crate) unsafe fn activity_instance(ids: u32) -> Option<[u32; 3]> {
    let page = top_page();
    if page == 0 || word(page, 0x14) != ids || word(MANAGER, 4) != 48 {
        return None;
    }
    let group = word(MANAGER, 12);
    if group & 3 != 0 || !ram(group, 56) || word(group, 8) != MANAGER || word(group, 52) != 0 {
        return None;
    }
    let child = word(group, 20);
    if child & 3 != 0 || !ram(child, 4) || word(child, 0) != page {
        return None;
    }
    Some([group, child, word(group, 32)])
}

#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
pub(super) unsafe fn top_page() -> u32 {
    let manager = MANAGER;
    // AP .043 app_list_get_page validates against the *total pages* at
    // +2. The first halfword counts activities. A nested Settings stack
    // can have three activities but five pages, including About and VELA.
    let activities = half(manager, 0);
    let pages = half(manager, 2);
    if activities == 0 || pages == 0 {
        return 0;
    }
    let get: unsafe extern "C" fn(u32, u32) -> u32 = transmute(0x0ca6a7cdusize);
    let page = get(manager, pages - 1);
    if page & 3 == 0 && ram(page, 0x34) {
        page
    } else {
        0
    }
}
#[cfg(chaos_p67_v4)]
pub(super) unsafe fn top_page() -> u32 {
    let current: unsafe extern "C" fn() -> u32 = transmute(S.page_current);
    let page = current();
    if page & 3 == 0 && ram(page, 168) && ((page + 47) as *const u8).read_volatile() != 4 {
        page
    } else {
        0
    }
}

pub(super) unsafe fn page_view(page: u32) -> u32 {
    let view = word(page, if cfg!(chaos_p67_v4) { 0x38 } else { 0x30 });
    if view & 3 == 0 && ram(view, 64) {
        view
    } else {
        0
    }
}

/// Re-resolve the current descriptor each time. Only compare these values,
/// never dereference a descriptor or view saved by a previous input callback.
#[cfg(not(chaos_p65))]
pub(crate) unsafe fn cursor_page() -> [u32; 4] {
    let descriptor = top_page();
    if descriptor == 0 {
        return [0; 4];
    }
    let ids = word(descriptor, 0x14);
    let dial = ids >> 16 == 16 && crate::platform::p67_display::showing_dial();
    [descriptor, ids, page_view(descriptor), dial as u32]
}
/// Resolve only the currently mounted native activity. Home panels have
/// independent lifetimes and are enumerated by the home adapter instead.
pub(crate) unsafe fn foreground_resource_root() -> u32 {
    let page = top_page();
    if page == 0 {
        return 0;
    }
    #[cfg(chaos_p65)]
    if word(page, 40) & 0x00ff00ff != 0x00020011 {
        return 0;
    }
    let id = half(page, 0x16);
    if matches!(id, 0 | 16 | 0xffff) || id == crate::app::app_id() as u32 {
        return 0;
    }
    let view = page_view(page);
    if view != 0 && word(view, 0x2c) & 1 == 0 {
        view
    } else {
        0
    }
}
pub(crate) unsafe fn top_id() -> u32 {
    let page = top_page();
    if page == 0 {
        0xffff
    } else {
        half(page, 0x16)
    }
}
