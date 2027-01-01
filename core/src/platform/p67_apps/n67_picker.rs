// SPDX-License-Identifier: Apache-2.0
//! .190 creates all preview tiles, including the current one. Only hide
//! downloaded, inactive identities found in both the chooser and manager.
use super::*;
use crate::platform::{
    self,
    n67_view::{child, count, is},
    p67_transitions::top_page,
};
use core::ffi::c_void;
static mut OWNED: [u32; LIMIT] = [0; LIMIT];
unsafe extern "C" fn gone(event: *mut c_void) {
    let tile = platform::motion_event_object(event) as u32;
    for p in &mut *ptr::addr_of_mut!(OWNED) {
        if *p == tile {
            *p = 0
        }
    }
}
unsafe fn key(tile: u32) -> Option<Key> {
    let image = child(child(tile, 0), 0);
    if !is(image, 0x2c6825bc) || !valid(image, 40) {
        return None;
    }
    let src = word(image, 36);
    let prefix = b"/data/app/watchface/market/";
    if !ram(src, 80) {
        return None;
    }
    let path = text::<80>(src).ok()?;
    let name = path
        .strip_prefix(prefix)?
        .split(|&b| b == 0)
        .next()?
        .strip_suffix(b"/preview.gpu")?;
    if name.is_empty() || name.len() >= ID || name.contains(&b'/') {
        return None;
    }
    let mut id = [0; ID];
    id[..name.len()].copy_from_slice(name);
    Some(id)
}
unsafe fn selectable(id: Key) -> bool {
    let manager = word(S.face_manager_slot as u32, 0);
    if !valid(manager, 120) {
        return false;
    }
    let head = manager + 112;
    let mut prev = head;
    for _ in 0..256 {
        let p = word(prev, 4);
        if p == head || !valid(p, 0x94) || word(p, 0) != prev {
            return false;
        }
        if eligible(p) == Ok(Some(id)) {
            return super::super::access::face_query(&id);
        }
        prev = p;
    }
    false
}
pub(in crate::platform) unsafe fn poll() {
    let page = top_page();
    if page == 0 || word(page, 20) != 0x20001 {
        return;
    }
    let view = child(word(page, 44), 0);
    if !is(view, 0x2c6917a8) {
        return;
    }
    for i in 0..count(view) {
        let tile = child(view, i);
        if !is(tile, 0x2c74e6e8) {
            continue;
        }
        let hide = key(tile).is_some_and(|id| selectable(id));
        let owned = (&*ptr::addr_of!(OWNED)).contains(&tile);
        if hide && !owned && word(tile, 28) & 1 == 0 {
            if let Some(i) = (&*ptr::addr_of!(OWNED)).iter().position(|p| *p == 0) {
                if platform::subscribe(tile as _, gone as *const () as _, 35, ptr::null_mut()) {
                    OWNED[i] = tile;
                    platform::lvx_object_add_flag(tile as _, 1);
                }
            }
        } else if owned && !hide {
            restore(tile)
        }
    }
}
unsafe fn restore(tile: u32) {
    for p in &mut *ptr::addr_of_mut!(OWNED) {
        if *p == tile {
            *p = 0
        }
    }
    if is(tile, 0x2c74e6e8) {
        platform::n67_view::unlisten(tile, gone);
        platform::lv_obj_clear_flag(tile as _, 1)
    }
}
pub(in crate::platform) unsafe fn release() {
    for p in OWNED {
        if p != 0 {
            restore(p)
        }
    }
}
