// SPDX-License-Identifier: Apache-2.0
//! The .031 launcher and control centre own separate activity views.
//! Only widgets and notifications belong to the home scroll hierarchy.
use super::{child, contains, count, data_range, flags, invalidate, object, rect, valid, word, S};
use crate::ui::{SCREEN_H as H, SCREEN_W as W};

unsafe fn activity(desc: usize, key: u32) -> u32 {
    let page = desc as u32;
    let root = word(page, 48);
    if word(page, 20) == key
        && word(page, 40) & 0x00ff00ff != 0x00020004
        && word(page, 40) >> 16 & 255 == 2
        && valid(root)
        && word(root, 0) == S.home_view_class as u32
    {
        root
    } else {
        0
    }
}

unsafe fn panel(home: u32, record: usize) -> u32 {
    let scroll = word(record as u32, 0);
    let content = word(record as u32, 12);
    if home == 0 || !object(scroll) || !contains(scroll, content) || !object(content) {
        return 0;
    }
    if scroll != home && !contains(home, scroll) {
        let outer = word(scroll, 4);
        if !contains(home, outer) || !contains(outer, scroll) {
            return 0;
        }
    }
    for i in 0..count(content).min(8) {
        let root = child(content, i);
        if valid(root) && word(root, 0) == S.home_box_class as u32 {
            let (_, _, w, h) = rect(root);
            if (w, h) == (W, H) {
                return root;
            }
        }
    }
    0
}

pub(crate) unsafe fn roots() -> [u32; 5] {
    let home = activity(S.home_scene, 0x100000);
    [
        super::super::launcher_root() as u32,
        activity(S.home_control_page, 0x4f0000),
        panel(home, S.home_widget_panel),
        panel(home, S.home_notice_panel),
        0,
    ]
}

pub(crate) unsafe fn launcher_view() -> u32 {
    let root = activity(S.launcher_page, 0x10000);
    if root == word(S.launcher_root_slot as u32, 0) {
        root
    } else {
        0
    }
}

pub(crate) unsafe fn launcher_still() -> bool {
    let root = launcher_view();
    if root == 0 {
        return true;
    }
    let (x, y, _, _) = rect(root);
    x == 0 && y == 0
}

pub(crate) unsafe fn dial_id() -> u32 {
    let desc = word(S.home_dial_id as u32, 0);
    if !data_range(desc as usize, 20) {
        return 0;
    }
    // The descriptor can be updated in place. Compare all twelve ID bytes.
    [8, 12, 16].into_iter().fold(desc, |hash, offset| {
        hash.rotate_left(7) ^ word(desc, offset)
    })
}

pub(crate) unsafe fn preview(index: usize, root: u32) -> Option<(u32, u32)> {
    if !matches!(index, 2 | 3) || !valid(root) {
        return None;
    }
    let parent = word(root, 4);
    if !object(parent) || count(parent) != 2 || child(parent, 0) != root {
        return None;
    }
    let image = child(parent, 1);
    if !valid(image) || word(image, 0) != S.home_img_class as u32 || rect(image) != rect(root) {
        return None;
    }
    // Only the borrowed sibling surface may be hidden. Never touch the
    // dial's own snapshot, even when both descriptors are in the same pool.
    let buf = word(image, 52);
    if !(0..3).any(|i| {
        let slot = S.dial_snapshot_pool as u32 + i * 8;
        word(slot, 0) == buf && word(slot, 4) & 1 == 1
    }) || !data_range(buf as usize, 28)
        || word(buf, 0) & 0xffff != 0x0f19
        || word(buf, 4) != (H as u32) << 16 | W as u32
        || word(buf, 8) & 0xffff != (3 * W) as u32
        || word(buf, 12) < (3 * W * H) as u32
        || !data_range(word(buf, 16) as usize, (3 * W * H) as usize)
    {
        return None;
    }
    Some((image, buf))
}

pub(crate) unsafe fn refresh(index: usize, root: u32) {
    if root != 0 && (1..=3).contains(&index) && roots()[index] == root && flags(root) & 1 == 0 {
        // Preview siblings exist only during motion. The stock scroll-end
        // callback destroys them and captures a new frame on the next drag.
        invalidate(root);
    }
}
