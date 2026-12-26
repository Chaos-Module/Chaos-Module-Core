// SPDX-License-Identifier: Apache-2.0
//! N67 local UI preferences. No module callbacks or native objects escape
//! the UI thread. Owners are released on rollback as well as normal stop.
use super::*;
use crate::cube_intake::module_id;
use chaos_sdk::DirectoryEntry;

pub(crate) const TOUCH: usize = 0;
pub(crate) const DOT: usize = 1;
const SPEED: usize = 2;
const COLOR: usize = 3;
static mut STATE: [(u32, u32); 4] = [(0, 0); 4];

fn choice(id: &[u8], v: u32) -> Option<usize> {
    match id {
        b"gyro_pointer\0" if v <= 2 => Some(TOUCH),
        b"floating_dot\0" if v <= 2 => Some(DOT),
        b"quick_app_animation\0" if v <= 3 => Some(SPEED),
        b"system_appearance\0" if v <= 3 => Some(COLOR),
        _ => None,
    }
}

pub(super) unsafe extern "C" fn effect(owner: u32, v: u32) -> i32 {
    let Some(i) = owner_index(owner) else {
        return -13;
    };
    if !STARTING.is_some_and(|pair| pair == (i, owner)) && !cube_pages::event_owner(owner) {
        return -13;
    }
    let Some(slot) = module_id(i).and_then(|id| choice(id, v)) else {
        return -22;
    };
    if STATE[slot].0 != 0 && STATE[slot].0 != owner {
        return -16;
    }
    STATE[slot] = (owner, v);
    0
}
pub(super) unsafe fn release(owner: u32) {
    for pair in &mut *ptr::addr_of_mut!(STATE) {
        if pair.0 == owner {
            *pair = (0, 0);
        }
    }
}
pub(crate) unsafe fn value(slot: usize) -> u32 {
    STATE[slot].1
}
pub(crate) unsafe fn fast(forward: bool) -> bool {
    value(SPEED) & (if forward { 1 } else { 2 }) != 0
}
pub(crate) unsafe fn background(canvas: *mut c_void) {
    let color = match value(COLOR) {
        1 => 0x081932,
        2 => 0x062823,
        3 => 0x211331,
        _ => return,
    };
    platform::lv_obj_set_style_bg_color(canvas, color, 0);
    platform::lv_obj_set_style_bg_opa(canvas, 255, 0);
}

fn root(id: &[u8], source: u32) -> Option<&'static [u8]> {
    match (id, source) {
        (b"application_management\0", 0) => Some(b"quickapp/app"),
        (b"application_management\0", 1) => Some(b"app"),
        (b"screen_capture\0", 0) => Some(b"chaos/media"),
        (b"screen_capture\0", 1) => Some(b"offlinelog"),
        _ => None,
    }
}
pub(super) unsafe extern "C" fn catalog(
    owner: u32,
    source: u32,
    offset: u32,
    out: *mut DirectoryEntry,
) -> i32 {
    let Some(i) = owner_index(owner) else {
        return -13;
    };
    if !cube_pages::callback_owner(owner) {
        return -13;
    }
    let Some(path) = module_id(i).and_then(|id| root(id, source)) else {
        return -13;
    };
    let Some((image, _)) = active(i) else {
        return -13;
    };
    if offset > 4088
        || offset % 8 != 0
        || !out.is_aligned()
        || !image.contains_writable(out as usize, mem::size_of::<[DirectoryEntry; 9]>())
    {
        return -22;
    }
    ptr::write_bytes(out, 0, 9);
    platform::directory::read_cube_directory(path, offset, core::slice::from_raw_parts_mut(out, 9))
}

pub(crate) fn media_path(path: &[u8]) -> bool {
    [b"chaos/media/".as_slice(), b"offlinelog/"]
        .iter()
        .any(|prefix| {
            path.strip_prefix(*prefix).is_some_and(|name| {
                chaos_sdk::valid_directory_component(name)
                    && name.starts_with(b"chaos-")
                    && (name.ends_with(b".png") || name.ends_with(b".bmp"))
            })
        })
}
