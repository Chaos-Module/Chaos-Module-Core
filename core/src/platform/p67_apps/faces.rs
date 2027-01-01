// SPDX-License-Identifier: Apache-2.0
//! Borrow the stock face catalogue on the UI thread. The caller receives
//! only copies. Neither manager nodes nor selector entries are writable here.
use super::{Result, BAD};
use crate::{
    generated_symbols::SYMBOLS as S,
    platform::p67_memory::{ram, word},
};
use core::ptr;

const LIMIT: usize = 64;
const ID: usize = 32;
const NAME: usize = 64;
const ENTRY: usize = ID + NAME;
pub(crate) const BYTES: usize = 8 + ENTRY * LIMIT;
type Key = [u8; ID];

fn valid(p: u32, bytes: u32) -> bool {
    p & 3 == 0 && ram(p, bytes)
}

unsafe fn byte(p: u32, offset: u32) -> u8 {
    ((p + offset) as *const u8).read_volatile()
}

unsafe fn text<const N: usize>(p: u32) -> Result<[u8; N]> {
    let mut out = [0; N];
    for i in 0..N {
        let b = ptr::read_volatile((p as *const u8).add(i));
        if b == 0 {
            let value = core::str::from_utf8(&out[..i]).map_err(|_| BAD)?;
            if value.chars().any(char::is_control) {
                return Err(BAD);
            }
            return Ok(out);
        }
        out[i] = b;
    }
    Err(BAD)
}

unsafe fn eligible(p: u32) -> Result<Option<Key>> {
    if !valid(p, 0x94) {
        return Err(BAD);
    }
    // Type 1 = downloaded. Current, deleted, system and AOD entries are
    // never selectable, even if their IDs were once saved by the caller.
    if byte(p, 0x88) != 1 || byte(p, 0x90) != 0 || byte(p, 0x91) != 0 {
        return Ok(None);
    }
    let id = text::<ID>(p + 8)?;
    if id[0] == 0 {
        return Err(BAD);
    }
    Ok(Some(id))
}

pub(crate) unsafe fn catalog(out: &mut [u8]) -> Result<i32> {
    if out.len() != BYTES {
        return Err(-22);
    }
    out.fill(0);
    let manager = word(S.face_manager_slot as u32, 0);
    if !valid(manager, 0x78) {
        return Err(-11);
    }
    let head = manager + 0x70;
    let mut prev = head;
    let mut count = 0usize;
    for _ in 0..=256 {
        let p = word(prev, 4);
        if p == head {
            if word(head, 0) != prev || word(S.face_manager_slot as u32, 0) != manager {
                return Err(BAD);
            }
            out[..4].copy_from_slice(&1u32.to_le_bytes());
            out[4..8].copy_from_slice(&(count as u32).to_le_bytes());
            return Ok(count as i32);
        }
        if !valid(p, 0x94) || word(p, 0) != prev {
            return Err(BAD);
        }
        prev = p;
        let Some(id) = eligible(p)? else {
            continue;
        };
        if count == LIMIT {
            return Err(-28);
        }
        let from = 8 + count * ENTRY;
        if out[8..from].chunks_exact(ENTRY).any(|e| e[..ID] == id) {
            return Err(BAD);
        }
        let name = text::<NAME>(p + 0x48).unwrap_or([0; NAME]);
        out[from..from + ID].copy_from_slice(&id);
        out[from + ID..from + ENTRY].copy_from_slice(&name);
        count += 1;
    }
    Err(BAD)
}

#[cfg(chaos_n67)]
#[path="n67_picker.rs"] mod picker;
pub(super) use picker::{poll, release};
#[cfg(not(chaos_n67))]
mod picker {
use super::*;
// The regular chooser mounts at most three tiles, initially the current
// face and its neighbours. Never compact the native array: sorting rebinds
// every page by its original index. Cover only the inner preview container
// (including its caption), leaving the tile and swipe geometry intact.
#[cfg(not(chaos_p65))]
use crate::platform::p67_transitions::cursor_page;
#[cfg(chaos_p65)]
use crate::platform::watch_display::cursor_page;
use crate::platform::{self};
use core::{ffi::c_void, mem::transmute};

const HIDDEN: u32 = 1;
const PICKER: u32 = 0x0002_0001;
const MAX_TILES: u32 = 128;
#[cfg(chaos_p65)]
const PAGE_BYTES: u32 = 0x20;
#[cfg(not(chaos_p65))]
const PAGE_BYTES: u32 = 0x30;
#[cfg(chaos_p65)]
const NODE_OFFSET: u32 = 0x14;
#[cfg(not(chaos_p65))]
const NODE_OFFSET: u32 = 0x24;
#[cfg(chaos_p65)]
const TILE_OFFSET: u32 = 0x18;
#[cfg(not(chaos_p65))]
const TILE_OFFSET: u32 = 0x28;
#[cfg(chaos_p65)]
const CHILD_COUNT: usize = S.lv_obj_get_child_count;
#[cfg(chaos_p65)]
const CHILD_AT: usize = S.lv_obj_get_child;
#[cfg(not(chaos_p65))]
const CHILD_COUNT: usize = S.child_count;
#[cfg(not(chaos_p65))]
const CHILD_AT: usize = S.child_at;
#[derive(Clone, Copy)]
struct Picker {
    view: u32,
    pages: u32,
    count: u32,
    active: u32,
    sorting: bool,
}

impl Picker {
    unsafe fn live() -> Option<Self> {
        let view = word(S.face_picker_view as u32, 0);
        if !valid(view, 0x90) || byte(S.face_picker_aod as u32, 0) != 0 {
            return None;
        }
        let [page, id, root, _] = cursor_page();
        let ctx = word(S.face_picker_context as u32, 0);
        if id != PICKER
            || !valid(page, if cfg!(chaos_p65) { 0x20 } else { 0x50 })
            || !valid(root, 56)
            || !valid(ctx, if cfg!(chaos_p65) { 0x48 } else { 0x20 })
        {
            return None;
        }
        #[cfg(chaos_p65)]
        let context_root = word(ctx, 0x0c);
        #[cfg(not(chaos_p65))]
        let context_root = word(ctx, 0);
        if (!cfg!(chaos_p65) && word(page, 0x4c) != S.face_picker_create as u32)
            || (!cfg!(chaos_p65) && word(ctx, 0x1c) != page)
            || context_root != root
            || word(view, 0) != S.face_view_class as u32
            || word(view, 4) != root
            || byte(view, 0x8d) & 1 == 0
            || word(view, 0x78) > 3
        {
            return None;
        }
        let count = word(view, 0x70);
        let active = word(view, 0x64);
        let pages = word(view, 0x68);
        #[cfg(chaos_p65)]
        let sorting = false;
        #[cfg(not(chaos_p65))]
        let sorting = byte(S.face_picker_sorting as u32, 0) != 0;
        if count == 0
            || count > MAX_TILES
            || active >= count
            || !valid(pages, count * 4)
            || (!cfg!(chaos_p65) && !sorting && word(ctx, 0x14).checked_add(1) != Some(count))
        {
            return None;
        }
        let picker = Self {
            view,
            pages,
            count,
            active,
            sorting,
        };
        let active_page = picker.page(active)?;
        let tile = word(active_page, TILE_OFFSET);
        if !valid(tile, 0x38)
            || word(view, 0x60) != tile
            || word(tile, 0x34) != active_page
            || word(tile, 0) != S.face_tile_class as u32
            || word(tile, 4) != view
        {
            return None;
        }
        Some(picker)
    }

    unsafe fn page(self, index: u32) -> Option<u32> {
        if index >= self.count {
            return None;
        }
        let p = word(self.pages, index * 4);
        if !valid(p, PAGE_BYTES) {
            return None;
        }
        let handler = word(p, 0);
        #[cfg(chaos_p65)]
        let recognized = handler == S.face_preview_create as u32;
        #[cfg(not(chaos_p65))]
        let recognized = handler == S.face_preview_create as u32
            || (handler == S.face_options_create as u32
                && index + 1 == self.count
                && word(p, NODE_OFFSET) == 0);
        if recognized {
            Some(p)
        } else {
            None
        }
    }

    unsafe fn suppressed(self, index: u32) -> Option<bool> {
        let page = self.page(index)?;
        #[cfg(not(chaos_p65))]
        if word(page, 0) == S.face_options_create as u32 {
            return Some(false);
        }
        let Some(id) = eligible(word(page, NODE_OFFSET)).ok()? else {
            return Some(false);
        };
        Some(super::super::access::face_query(&id))
    }

    // P65 mounts preview, edit and delete actions in each native face tile.
    // Cover only the preview subtree and validate all siblings before use.
    unsafe fn content(self, p: u32) -> Option<u32> {
        let tile = word(p, TILE_OFFSET);
        if !valid(tile, 0x38)
            || word(tile, 0) != S.face_tile_class as u32
            || word(tile, 4) != self.view
            || word(tile, 0x34) != p
            || word(p, 0) != S.face_preview_create as u32
        {
            return None;
        }
        let count: unsafe extern "C" fn(u32) -> u32 = transmute(CHILD_COUNT);
        let child: unsafe extern "C" fn(u32, i32) -> u32 = transmute(CHILD_AT);
        let children = count(tile);
        #[cfg(chaos_p65)]
        let expected = 3;
        #[cfg(not(chaos_p65))]
        let expected = 1;
        if children != expected {
            return None;
        }
        let obj = child(tile, 0);
        if !valid(obj, 0x38) || word(obj, 4) != tile {
            return None;
        }
        #[cfg(chaos_p65)]
        for index in 1..children {
            let sibling = child(tile, index as i32);
            if !valid(sibling, 0x38) || word(sibling, 4) != tile {
                return None;
            }
        }
        Some(obj)
    }

    unsafe fn destination(self, forward: bool) -> Option<u32> {
        let mut i = self.active;
        while let Some(j) = if forward {
            i.checked_add(1).filter(|&v| v < self.count)
        } else {
            i.checked_sub(1)
        } {
            if !self.suppressed(j)? {
                return Some(j);
            }
            i = j;
        }
        None
    }
}

#[derive(Clone, Copy)]
struct State {
    view: u32,
    previous: u32,
    // Identity comparisons only. Re-resolve the whole live view before
    // clearing a flag, and never clear a pre-existing native hidden flag.
    owned: [(u32, u32); if cfg!(chaos_p65) { 9 } else { 3 }],
}
const EMPTY: State = State {
    view: 0,
    previous: 0,
    owned: [(0, 0); if cfg!(chaos_p65) { 9 } else { 3 }],
};
static mut STATE: State = EMPTY;
static mut TIMER: *mut c_void = ptr::null_mut();

unsafe fn update(picker: Picker, release: bool) {
    let old = if STATE.view == picker.view {
        STATE
    } else {
        EMPTY
    };
    let mut next = State {
        view: picker.view,
        previous: old.previous,
        ..EMPTY
    };
    let mut mounted = 0;
    for i in 0..picker.count {
        let Some(p) = picker.page(i) else {
            continue;
        };
        if word(p, TILE_OFFSET) == 0 {
            continue;
        }
        let Some(inner) = picker.content(p) else {
            continue;
        };
        let owned = old.owned.contains(&(p, inner));
        let hidden = word(inner, 0x2c) & HIDDEN != 0;
        let capacity = next.owned.len();
        if !release && picker.suppressed(i) == Some(true) && mounted < capacity {
            if !hidden {
                platform::lvx_object_add_flag(inner as _, HIDDEN);
            }
            if !hidden || owned {
                next.owned[mounted] = (p, inner);
                mounted += 1;
            }
        } else if owned && hidden {
            platform::lv_obj_clear_flag(inner as _, HIDDEN);
        }
    }
    if !release && !picker.sorting && byte(picker.view, 0x8d) == 3 {
        if picker.suppressed(picker.active) == Some(true) {
            let forward = picker.active > old.previous;
            if let Some(j) = picker
                .destination(forward)
                .or_else(|| picker.destination(!forward))
            {
                let goto: unsafe extern "C" fn(u32, u32, u32) = transmute(S.tile_goto_page_id);
                goto(picker.view, j, 0);
                next.previous = j;
            }
        } else {
            next.previous = picker.active;
        }
    }
    STATE = next;
}

unsafe fn stop() {
    let timer = ptr::replace(ptr::addr_of_mut!(TIMER), ptr::null_mut());
    if !timer.is_null() {
        platform::lv_timer_del(timer);
    }
    STATE = EMPTY;
}
unsafe extern "C" fn follow(_: *mut c_void) {
    if let Some(picker) = Picker::live() {
        update(picker, false);
    } else {
        stop();
    }
}
pub(in crate::platform) unsafe fn poll() {
    // 150 ms service poll is normally one slot read. Only a matching
    // foreground picker with a live policy gets a short-lived frame timer.
    if TIMER.is_null() {
        if let Some(picker) = Picker::live() {
            update(picker, false);
            TIMER = platform::lv_timer_create(follow, 20, ptr::null_mut());
        }
    }
}
pub(in crate::platform) unsafe fn release() {
    if STATE.view != 0 {
        if let Some(picker) = Picker::live() {
            update(picker, true);
        }
    }
    stop();
}
}
