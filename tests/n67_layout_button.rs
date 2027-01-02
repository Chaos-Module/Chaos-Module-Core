// SPDX-License-Identifier: Apache-2.0
//! Exercise the production N67 button lease with a mock LVGL object tree.
//! rustc --edition=2021 --test tests/n67_layout_button.rs -o layout-test
use core::ffi::c_void;
use std::{cell::RefCell, sync::Mutex};

#[path = "../core/src/platform/n67_display/layout_button.rs"]
mod layout_button;

const GRID: u32 = 1;
const LAYER: u32 = 2;
const BUTTON: u32 = 3;
const NEW: u32 = 4;
const ROOT: u32 = 5;
const ORIGINAL: u32 = 0x412;
type Callback = unsafe extern "C" fn(*mut c_void);
static UI_THREAD: Mutex<()> = Mutex::new(());

struct Tree {
    slot: u32,
    parent: [u32; 6],
    flags: [u32; 6],
    listener: [Option<Callback>; 6],
    deny: bool,
    mutations: usize,
}
thread_local! {
    static TREE: RefCell<Tree> = const { RefCell::new(Tree {
        slot: BUTTON, parent: [0,ROOT,ROOT,ROOT,ROOT,0], flags: [ORIGINAL;6],
        listener: [None;6], deny:false, mutations:0,
    }) };
}
fn tree<T>(f: impl FnOnce(&mut Tree) -> T) -> T {
    TREE.with(|t| f(&mut t.borrow_mut()))
}
fn word(grid: u32, slot: u32) -> u32 {
    assert_eq!((grid, slot), (GRID, 72));
    tree(|s| s.slot)
}
fn is(obj: u32, class: u32) -> bool {
    assert_eq!(class, 0x2c68da18);
    matches!(obj, BUTTON | NEW)
}
mod home {
    use super::*;
    pub fn flags(p: u32) -> u32 {
        tree(|s| s.flags[p as usize])
    }
    pub fn parent(p: u32) -> u32 {
        tree(|s| s.parent[p as usize])
    }
    pub fn listen(p: u32, cb: Callback, event: u32) -> bool {
        assert_eq!(event, 35);
        tree(|s| {
            if s.deny {
                return false;
            }
            assert!(s.listener[p as usize].replace(cb).is_none());
            true
        })
    }
    pub fn unlisten(p: u32, cb: Callback) {
        let old = tree(|s| s.listener[p as usize].take().unwrap());
        assert!(std::ptr::fn_addr_eq(old, cb));
    }
}
mod platform {
    use super::*;
    pub fn motion_event_object(e: *mut c_void) -> *mut c_void {
        e
    }
    pub fn lvx_object_add_flag(p: *mut c_void, mask: u32) {
        assert_eq!(mask, 1);
        tree(|s| {
            s.flags[p as usize] |= mask;
            s.mutations += 1;
        })
    }
    pub fn lv_obj_clear_flag(p: *mut c_void, mask: u32) {
        assert_eq!(mask, 1);
        tree(|s| {
            s.flags[p as usize] &= !mask;
            s.mutations += 1;
        })
    }
}
fn sync() {
    unsafe { layout_button::sync(GRID, LAYER) }
}
fn release() {
    unsafe { layout_button::release() }
}

#[test]
fn repeated_frames_and_native_reshow_restore_only_hidden_bit() {
    let _ui = UI_THREAD.lock().unwrap();
    sync();
    sync();
    assert_eq!(home::flags(BUTTON), ORIGINAL | 1);
    assert_eq!(tree(|s| s.mutations), 1);
    tree(|s| s.flags[BUTTON as usize] = ORIGINAL | 0x8000);
    sync();
    assert_eq!(home::flags(BUTTON), ORIGINAL | 0x8001);
    release();
    release();
    assert_eq!(home::flags(BUTTON), ORIGINAL | 0x8000);
    assert_eq!(tree(|s| s.mutations), 3);
}
#[test]
fn initially_hidden_stays_hidden() {
    let _ui = UI_THREAD.lock().unwrap();
    tree(|s| s.flags[BUTTON as usize] |= 1);
    sync();
    release();
    assert_eq!(tree(|s| s.mutations), 0);
    assert_eq!(home::flags(BUTTON), ORIGINAL | 1);
}
#[test]
fn replacement_and_delete_do_not_modify_recycled_button() {
    let _ui = UI_THREAD.lock().unwrap();
    sync();
    tree(|s| s.slot = NEW);
    sync();
    assert_eq!(home::flags(BUTTON), ORIGINAL);
    assert_eq!(home::flags(NEW), ORIGINAL | 1);
    let cb = tree(|s| s.listener[NEW as usize].take().unwrap());
    unsafe {
        cb(NEW as *mut c_void);
    }
    tree(|s| s.flags[NEW as usize] = 0x101);
    release();
    assert_eq!(home::flags(NEW), 0x101);
}
#[test]
fn reject_wrong_class_foreign_parent_or_untracked_widget() {
    let _ui = UI_THREAD.lock().unwrap();
    for slot in [0, GRID, ROOT, LAYER] {
        tree(|s| s.slot = slot);
        sync();
    }
    tree(|s| {
        s.slot = BUTTON;
        s.parent[BUTTON as usize] = NEW;
    });
    sync();
    tree(|s| {
        s.parent[BUTTON as usize] = ROOT;
        s.parent[LAYER as usize] = NEW;
    });
    sync();
    tree(|s| {
        s.parent[LAYER as usize] = ROOT;
        s.deny = true;
    });
    sync();
    release();
    assert_eq!(tree(|s| s.mutations), 0);
}
#[test]
fn moved_button_is_no_longer_owned() {
    let _ui = UI_THREAD.lock().unwrap();
    sync();
    tree(|s| s.parent[BUTTON as usize] = NEW);
    sync();
    release();
    assert_eq!(tree(|s| s.mutations), 1);
    assert!(tree(|s| s.listener[BUTTON as usize].is_none()));
}
