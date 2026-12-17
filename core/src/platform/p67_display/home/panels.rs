// SPDX-License-Identifier: Apache-2.0
//! 4.103.053 uses a vertical cross view and a lazy horizontal tile view.
//! Only inspect the foreground page on the UI owner. Views can be recycled
//! without changing the page descriptor or the address of the tile view.
use super::{child, contains, data_range, object, valid, word, S};
use core::{mem::transmute, ptr::read_volatile};

unsafe fn byte(base: u32, off: u32) -> u8 {
    read_volatile((base + off) as *const u8)
}

unsafe fn current() -> u32 {
    let get: unsafe extern "C" fn() -> u32 = transmute(S.page_current);
    get()
}

unsafe fn page(desc: u32, key: u32) -> u32 {
    let root = word(desc, 0x38);
    if word(desc, 20) == key && byte(desc, 45) == 0x11 && valid(root) {
        root
    } else {
        0
    }
}

unsafe fn window(parent: u32, win: u32) -> u32 {
    if contains(parent, win) && word(win, 0) == S.home_box_class as u32 {
        win
    } else {
        0
    }
}

unsafe fn tile(pager: u32, table: u32, index: u32, callbacks: &[usize]) -> u32 {
    let record = word(table, 4 * index);
    if !data_range(record as usize, 80) {
        return 0;
    }
    let callback = word(record, 0) as usize;
    if !callbacks.contains(&callback) {
        return 0;
    }
    let view = word(record, 0x30);
    if contains(pager, view)
        && word(view, 0) == S.home_tile_class as u32
        && word(view, 0x34) == record
    {
        view
    } else {
        0
    }
}

unsafe fn tiles(host: u32, ctx: u32, out: &mut [u32; 5]) -> u32 {
    let pager = word(ctx, 0x44);
    if !data_range(pager as usize, 0xb0)
        || !contains(host, pager)
        || word(pager, 0) != S.home_tiles_class as u32
        || byte(pager, 0xae) & 2 != 0
    {
        return 0;
    }
    let count = word(pager, 0x90);
    let active = word(pager, 0x84);
    let table = word(pager, 0x88);
    if !(3..=128).contains(&count)
        || active >= count
        || !data_range(table as usize, count as usize * 4)
    {
        return 0;
    }
    // First is the watchface, last the control center. The active widget
    // replaces its predecessor when the firmware recycles a tile.
    let index = if (1..count - 1).contains(&active) {
        active
    } else {
        1
    };
    out[2] = tile(
        pager,
        table,
        index,
        &[S.home_widget_create, S.home_widget_add_create],
    );
    let last = tile(pager, table, count - 1, &[S.home_control_create]);
    let control = word(S.home_control_context as u32, 0);
    if last != 0 && data_range(control as usize, 60) && word(control, 56) == pager {
        out[1] = window(last, word(control, 4));
    }
    pager
}

struct Home {
    roots: [u32; 5],
    pager: u32,
}

unsafe fn scene() -> Home {
    let mut home = Home {
        roots: [0; 5],
        pager: 0,
    };
    let desc = S.home_scene as u32;
    let root = page(desc, 0x100000);
    let ctx = word(desc, 0x44);
    let mut parent = word(S.home_cross_root as u32, 0);
    if root == 0
        || !data_range(ctx as usize, 88)
        || byte(ctx, 6) != 1
        || !contains(root, parent)
        || !object(parent)
    {
        return home;
    }
    for direction in 0..4 {
        let record = S.home_panel_table as u32 + (3 - direction) * 20;
        let panel = word(record, 0);
        if !contains(parent, panel) || !object(panel) || word(panel, 24) != direction {
            return home;
        }
        let content = word(record, 12);
        // Each panel has a spacer, the next nesting host and the outer
        // content. The latter two are siblings, never interchangeable.
        let inner = child(panel, 1);
        if !object(inner) || inner == content || inner == word(record, 8) {
            return home;
        }
        if contains(panel, content) && object(content) && content != word(record, 8) {
            if direction == 0 {
                let notice = word(S.home_notice_context as u32, 0);
                if data_range(notice as usize, 68) && word(notice, 12) == panel {
                    home.roots[3] = window(content, word(notice, 8));
                }
            } else if direction == 1 && content == word(S.launcher_root_slot as u32, 0) {
                // The embedded launcher takes content directly, with no xwin.
                home.roots[0] = content;
            }
        }
        parent = inner;
    }
    if parent == word(S.home_dial_host as u32, 0) && word(ctx, 0x28) == parent {
        home.pager = tiles(parent, ctx, &mut home.roots);
    }
    home
}

pub(crate) unsafe fn roots() -> [u32; 5] {
    let desc = current();
    if desc == S.home_scene as u32 {
        return scene().roots;
    }
    let mut roots = [0; 5];
    if desc == S.home_notifications as u32 {
        roots[4] = page(desc, 0x140001);
    }
    roots
}

pub(crate) unsafe fn launcher_still() -> bool {
    if current() != S.home_scene as u32 {
        // Other foreground pages have independent resource walks.
        return true;
    }
    let pager = scene().pager;
    if pager == 0 {
        return false;
    }
    let scrolling: unsafe extern "C" fn() -> u32 = transmute(S.home_scrolling);
    let moving: unsafe extern "C" fn(u32) -> u32 = transmute(S.home_view_scrolling);
    scrolling() == 0 && moving(pager) == 0
}

// The notification app owns its borrowed image until the delete callback.
// Render only a live full-size xwin into that same active slot. Horizontal
// tiles are live views on this firmware and have no private preview slots.
pub(super) unsafe fn preview(root: u32) -> Option<(u32, u32)> {
    let ctx = word(S.home_notice_context as u32, 0);
    if !data_range(ctx as usize, 68) || word(ctx, 8) != root {
        return None;
    }
    let image = word(ctx, 60);
    if !contains(word(root, 4), image) || word(image, 0) != S.home_img_class as u32 {
        return None;
    }
    let buf = word(image, 0x34);
    if !data_range(buf as usize, 28)
        || !(0..3).any(|i| {
            let slot = S.dial_snapshot_pool as u32 + 80 * i;
            word(slot, 0) == buf && byte(slot, 76) & 1 != 0
        })
        || word(buf, 0) & 0xffff != 0x0f19
        || word(buf, 4) != (480 << 16 | 336)
        || word(buf, 8) & 0xffff != 1008
        || !(483840..=1048576).contains(&word(buf, 12))
        || !data_range(word(buf, 16) as usize, 483840)
    {
        return None;
    }
    Some((image, buf))
}

pub(crate) unsafe fn refresh(i: usize, root: u32) {
    if root == 0 || !(1..=3).contains(&i) || roots()[i] != root {
        return;
    }
    let invalidate: unsafe extern "C" fn(u32) = transmute(S.surface_invalidate);
    if i != 3 {
        invalidate(root);
        return;
    }
    let Some((image, buf)) = preview(root) else {
        invalidate(root);
        return;
    };
    let (_, _, w, h) = super::rect(root);
    if (w, h) != (336, 480) {
        return;
    }
    let draw: unsafe extern "C" fn(u32, u32, u32) -> u32 = transmute(S.home_redraw);
    if draw(root, 15, buf) == 1 && roots()[3] == root && preview(root) == Some((image, buf)) {
        super::drop_image(buf);
        crate::platform::lv_image_set_src(image as _, buf as _);
    }
}
