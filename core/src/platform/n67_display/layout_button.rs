// SPDX-License-Identifier: Apache-2.0
//! The native layout selector is a *sibling* of the grid, not its child.
//! Hide the whole button (including hit testing) only while our layer owns
//! the launcher. LVGL callbacks and polling both run on the UI thread.
use super::{home, is, platform, word};
use core::{ffi::c_void, ptr};

const HIDDEN: u32 = 1;
const DELETE: u32 = 35;
// Same .190 field and type as scene::poll and selector::poll.
const BUTTON_CLASS: u32 = 0x2c68da18;
const BUTTON_SLOT: u32 = 72;

#[derive(Clone, Copy)]
struct Lease {
    button: u32,
    root: u32,
    was_hidden: bool,
}
static mut LEASE: Option<Lease> = None;

unsafe extern "C" fn deleted(event: *mut c_void) {
    let target = platform::motion_event_object(event) as u32;
    if LEASE.is_some_and(|lease| lease.button == target) {
        LEASE = None;
    }
}

pub(super) unsafe fn release() {
    let Some(old) = ptr::replace(ptr::addr_of_mut!(LEASE), None) else {
        return;
    };
    if !is(old.button, BUTTON_CLASS) {
        return;
    }
    home::unlisten(old.button, deleted);
    if !old.was_hidden
        && home::parent(old.button) == old.root
        && home::flags(old.button) & HIDDEN != 0
    {
        platform::lv_obj_clear_flag(old.button as _, HIDDEN);
    }
}

pub(super) unsafe fn sync(grid: u32, layer: u32) {
    let root = home::parent(grid);
    let button = word(grid, BUTTON_SLOT);
    if root == 0
        || home::parent(layer) != root
        || !is(button, BUTTON_CLASS)
        || home::parent(button) != root
    {
        release();
        return;
    }
    if !LEASE.is_some_and(|old| old.button == button && old.root == root) {
        release();
        if !home::listen(button, deleted, DELETE) {
            return;
        }
        LEASE = Some(Lease {
            button,
            root,
            was_hidden: home::flags(button) & HIDDEN != 0,
        });
    }
    // The native launcher can show its selector again after a scroll.
    if home::flags(button) & HIDDEN == 0 {
        platform::lvx_object_add_flag(button as _, HIDDEN);
    }
}
