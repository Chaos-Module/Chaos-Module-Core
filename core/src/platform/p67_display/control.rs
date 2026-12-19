// SPDX-License-Identifier: Apache-2.0
//! .043 UI task. Keep the shortcut outside both stock sort arrays.
use super::{data_range, home, theme::storage};
use crate::{app, components, generated_symbols::SYMBOLS as S, platform, settings_entry};
use core::{ffi::c_void, mem::transmute, ptr};

const PREF: &[u8] = b"/data/chaos/control.v1\0";
const TMP: &[u8] = b"/data/chaos/control.v1.new\0";
const ICON: &[u8] = concat!(env!("CHAOS_ASSET_DIR"), "/settings_chaos_icon.bin\0").as_bytes();
const ADD: &[u8] = b"/resource/app/control_center/icon/add.bin\0";
const REMOVE: &[u8] = b"/resource/app/control_center/icon/delete.bin\0";

#[derive(Clone, Copy, PartialEq)]
struct Layout {
    root: u32,
    editing: bool,
    enabled: bool,
    shown: u32,
    y: Option<i32>,
}
static mut LIVE: Option<(u32, Layout, u32)> = None;
static mut ENABLED: Option<bool> = None;

unsafe fn slot(i: usize) -> u32 {
    (S.control_views as *const u32).add(i).read_volatile()
}
unsafe fn editing() -> bool {
    (S.control_editing as *const u8).read_volatile() == 1
}
unsafe extern "C" fn deleted(event: *mut c_void) {
    if let Some((row, _, _)) = LIVE {
        let e = event.cast::<u32>();
        if !e.is_null() && *e == row && *e.add(1) == row {
            LIVE = None;
        }
    }
}
unsafe extern "C" fn click(event: *mut c_void) {
    let Some((_, state, _)) = LIVE else { return };
    if !settings_entry::visible()
        || !app::registered()
        || slot(0) != state.root
        || editing() != state.editing
        || ENABLED != Some(state.enabled)
    {
        return;
    }
    if state.editing {
        let bytes = if state.enabled { b"CC0" } else { b"CC1" };
        if storage::commit(PREF, TMP, bytes).is_ok() {
            ENABLED = Some(!state.enabled);
        }
    } else if state.enabled {
        settings_entry::row_click(event);
    }
}

unsafe fn layout(root: u32) -> Option<Layout> {
    if !settings_entry::visible() || !app::registered() {
        return None;
    }
    let editing = editing();
    let enabled = match ENABLED {
        Some(v) => v,
        None => {
            let mut buf = [0; 3];
            let v = storage::read(PREF, &mut buf, true).is_ok() && buf == *b"CC1";
            ENABLED = Some(v);
            v
        }
    };
    if !editing && !enabled {
        return None;
    }
    let active = slot(3);
    let available = slot(6);
    if !home::object(active)
        || !home::object(available)
        || home::parent(active) != root
        || home::parent(available) != root
    {
        return None;
    }
    let shown = home::count(active);
    let other = home::count(available);
    if shown + other != 9 || shown < 6 {
        return None;
    }
    let (group, n) = if enabled {
        (active, shown)
    } else {
        (available, other)
    };
    let y = if n % 2 == 1 {
        let (_, top, w, h) = home::rect(group);
        let pitch = if editing { 184 } else { 140 };
        if w != 336 || h != ((n as i32 + 1) / 2) * pitch - 12 {
            return None;
        }
        // The stock editor sets 44 px of top padding. Align relative to
        // the first grid in that mode, so scroll and padding cancel out.
        let origin = if editing {
            home::rect(active).1
        } else {
            home::rect(root).1 - platform::list_scroll_y(root as _)
        };
        let offset = top - origin + h - (pitch - 12);
        if !(0..=1800).contains(&offset) {
            return None;
        }
        Some(offset)
    } else {
        None
    };
    Some(Layout {
        root,
        editing,
        enabled,
        shown,
        y,
    })
}

unsafe fn mount(state: Layout) {
    let root = state.root;
    let b = components::backend();
    let height = if state.editing { 172 } else { 128 };
    let row = (b.object_create)(root as _);
    if row.is_null() {
        return;
    }
    (b.object_flatten)(row);
    (b.object_clear_flag)(row, chaos_ui::FLAG_CLICKABLE | chaos_ui::FLAG_SCROLLABLE);
    let tile = if let Some(y) = state.y {
        // LV_OBJ_FLAG_IGNORE_LAYOUT follows scroll, unlike FLOATING.
        (b.object_add_flag)(row, 1 << 17);
        (b.object_set_size)(row, 156, height);
        (b.object_align)(row, chaos_ui::ALIGN_TOP_LEFT, 174, y);
        row
    } else {
        (b.object_set_size)(row, 324, height);
        let group = slot(if state.enabled { 3 } else { 6 });
        let Some(i) = (0..home::count(root)).find(|&i| home::child(root, i) == group) else {
            platform::lvx_object_delete(row);
            return;
        };
        let order: unsafe extern "C" fn(*mut c_void, i32) = transmute(S.child_move);
        order(row, i as i32 + 1);
        let cell = (b.object_create)(row);
        if !cell.is_null() {
            (b.object_flatten)(cell);
            (b.object_clear_flag)(cell, chaos_ui::FLAG_CLICKABLE | chaos_ui::FLAG_SCROLLABLE);
            (b.object_set_size)(cell, 156, height);
            (b.object_align)(cell, chaos_ui::ALIGN_TOP_LEFT, 0, 0);
        }
        cell
    };
    let badge = state
        .editing
        .then_some(if state.enabled { REMOVE } else { ADD }.as_ptr().cast());
    if tile.is_null()
        || !chaos_ui::control_tile(
            &b,
            &components::image_backend(),
            tile,
            ICON.as_ptr().cast(),
            badge,
            b"Chaos\0",
            click,
        )
        || !home::listen(row as u32, deleted, 36)
    {
        platform::lvx_object_delete(row);
        return;
    }
    LIVE = Some((row as u32, state, home::child(tile as u32, 0)));
}

// Compare only against an object already discovered in the live control tree.
pub(crate) unsafe fn is_tile(obj: u32) -> bool {
    { LIVE }.is_some_and(|(_, _, tile)| tile != 0 && obj == tile)
}

pub(crate) unsafe fn tick() {
    if super::power() != 2 {
        return;
    }
    let root = ptr::read_volatile(S.home_control_root as *const u32);
    if !data_range(root as usize, 64)
        || root != slot(0)
        || ptr::read_volatile(root as *const u32) != S.home_box_class as u32
        || (home::rect(root).0 != 0 && (settings_entry::visible() || matches!(LIVE, None)))
        || !super::frame_idle()
    {
        return;
    }
    let next = layout(root);
    if let Some((row, current, _)) = LIVE {
        if current.root != root || !home::contains(root, row) {
            return;
        }
        if next == Some(current) {
            return;
        }
        LIVE = None;
        platform::lvx_object_delete(row as _);
    }
    if let Some(state) = next {
        mount(state);
    }
}
