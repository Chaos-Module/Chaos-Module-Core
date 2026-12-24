// SPDX-License-Identifier: Apache-2.0
//! Local glass sits above the stock state surface, below its icons. Keep
//! shape discovery and allocation outside the short scrolling callback.
use super::{
    display, home, pixels::Sprite, platform, ptr, selector, Batch, Obj, Texture, ATLAS,
    DELETE,
};
const ITEMS: usize = 18; // sixteen tiles, the edit button and the layout button
#[derive(Clone, Copy, Default)]
struct Glass {
    target: u32,
    epoch: u32,
    region: usize,
    pos: (i32, i32),
    sprite: Option<Sprite>,
    opacity: u32,
    original: u32,
    tint: u32,
}
static mut ROWS: [Glass; ITEMS] = [Glass {
    target: 0,
    epoch: 0,
    region: 0,
    pos: (0, 0),
    sprite: None,
    opacity: 0,
    original: 0,
    tint: 0,
}; ITEMS];
static mut TEXTURES: [Texture; ITEMS] = [const { Texture::EMPTY }; ITEMS];
static mut TIMER: Obj = ptr::null_mut();
unsafe extern "C" fn gone(e: Obj) {
    let id = platform::motion_event_object(e) as u32;
    for row in &mut *ptr::addr_of_mut!(ROWS) {
        if id == row.target {
            *row = Glass::default();
            super::RETIRED = true;
        }
    }
}
unsafe fn drop_glass(i: usize) {
    let old = core::mem::take(&mut ROWS[i]);
    if old.target == 0 {
        return;
    }
    home::unlisten(old.target, gone);
    if home::style(old.target, 29) == old.tint {
        home::set(old.target, 29, old.original);
    }
    home::unlisten(old.target, draw);
    home::invalidate(old.target);
    super::RETIRED = true;
}
pub(super) unsafe fn clear() {
    animate(false);
    selector::release();
    for i in 0..ITEMS {
        drop_glass(i);
    }
}
pub(super) unsafe fn retire(batch: &mut Batch) -> bool {
    let mut done = selector::retire(batch);
    for i in 0..ITEMS {
        if ROWS[i].target == 0 {
            done &= TEXTURES[i].retire(batch);
        }
    }
    done
}
pub(super) unsafe fn animate(enabled: bool) {
    if enabled && TIMER.is_null() {
        TIMER = platform::lv_timer_create(scroll, 50, ptr::null_mut());
    } else if !enabled && !TIMER.is_null() {
        let old = TIMER;
        TIMER = ptr::null_mut();
        platform::lv_timer_del(old);
    }
}
unsafe fn same_origin(old: (i32, i32), pos: (i32, i32), s: Sprite) -> bool {
    if old == pos {
        return true;
    }
    s.scale == 2
        && old.0.min(old.1).min(pos.0).min(pos.1) >= 0
        && old.0 / 2 == pos.0 / 2
        && old.1 / 2 == pos.1 / 2
}
// No full tree traversal, heap allocation or capture on the sprite path.
// Deletion events invalidate bindings synchronously on the same UI thread.
unsafe extern "C" fn scroll(timer: Obj) {
    if timer != TIMER || timer.is_null() || display::power() != 2 {
        return;
    }
    let Some(cfg) = super::SETTINGS else {
        return;
    };
    if !crate::cube_runtime::live_owner(cfg.owner) {
        return;
    }
    if cfg.flags & 128 != 0 {
        if let Some(now) = platform::motion_milliseconds() {
            selector::follow(now);
        }
    }
    if !home::stable() {
        return;
    }
    let mut batch = Batch::default();
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    if cfg.flags & 2 != 0 && super::LAYERS[1].texture != 0 {
        // The battery can scroll even with button glass disabled.
        let root = super::LAYERS[1].parent;
        if super::visible(root) {
            super::follow_battery(root);
        }
    }
    let Some(atlas) = super::material() else {
        return;
    };
    for i in 0..ITEMS {
        let old = ROWS[i];
        let Some(shape) = old.sprite else {
            continue;
        };
        if old.target == 0 || old.epoch != super::GENERATION {
            continue;
        }
        let (x, y, w, h) = home::control_rect(old.target);
        if w != (shape.scale * shape.w) as i32
            || h != (shape.scale * shape.h) as i32
            || same_origin(old.pos, (x, y), shape)
            || !super::visible(old.target)
        {
            continue;
        }
        if let Some(_) = TEXTURES[i].paint(&mut batch, shape.w, shape.h, true, |out| {
            shape.paint(out, atlas, x, y, false)
        }) {
            home::invalidate(old.target);
            ROWS[i].pos = (x, y);
        }
    }
}
unsafe fn collect(
    node: u32,
    nodes: &mut [u32; ITEMS],
    count: &mut usize,
    depth: u32,
    budget: &mut usize,
) {
    if node == 0 || depth == 0 {
        return;
    }
    for i in 0..home::count(node) {
        if *count == ITEMS || *budget == 0 {
            return;
        }
        *budget -= 1;
        let p = home::child(node, i);
        if p == 0 || home::flags(p) & 1 != 0 {
            continue;
        }
        let button = home::button(p);
        #[cfg(chaos_application_service)]
        let button = button || display::control::is_tile(p);
        #[cfg(chaos_p65)]
        let button = button || home::watch_art::is_tile(p);
        if button {
            nodes[*count] = p;
            *count += 1;
        } else {
            collect(p, nodes, count, depth - 1, budget);
        }
    }
}
pub(super) unsafe fn update(
    roots: [u32; 5],
    flags: u32,
    active_opacity: u32,
    epoch: u32,
    atlas: &[u32; ATLAS],
    batch: &mut Batch,
) -> u32 {
    let mut nodes = [0; ITEMS];
    let mut count = 0;
    let launcher = if flags & 32 != 0 {
        home::style_button(roots[0])
    } else {
        0
    };
    if launcher != 0 {
        nodes[0] = launcher;
        count = 1;
    }
    if flags & 16 != 0 {
        collect(roots[1], &mut nodes, &mut count, 6, &mut 256);
    }
    let mut dirty = 0;
    for i in 0..ITEMS {
        if ROWS[i].target != 0 && !nodes[..count].contains(&ROWS[i].target) {
            dirty |= 1 << ROWS[i].region;
            drop_glass(i);
        }
    }
    for &p in &nodes[..count] {
        let region = usize::from(p != launcher);
        let (x, y, w, h) = home::control_rect(p);
        let Some(i) = (0..ITEMS)
            .find(|&j| ROWS[j].target == p)
            .or_else(|| (0..ITEMS).find(|&j| ROWS[j].target == 0))
        else {
            break;
        };
        let old = ROWS[i];
        let radius = home::style(p, 12);
        #[cfg(chaos_p65)]
        let radius = if region == 1 && home::watch_art::is_tile(p) { 64 } else { radius };
        let Some(shape) = Sprite::new(w, h, radius) else {
            drop_glass(i);
            continue;
        };
        if !super::visible(p) {
            continue;
        }
        let current = home::style(p, 29);
        let original = if old.target != 0 && current == old.tint {
            old.original
        } else {
            current
        };
        let tint = (original.min(255) * active_opacity + 50) / 100;
        let opacity = atlas[0] >> 24;
        let remask = old.sprite != Some(shape) || old.opacity != opacity;
        if !remask
            && old.epoch == epoch
            && same_origin(old.pos, (x, y), shape)
            && current == old.tint
        {
            continue;
        }
        if old.target == 0 && !home::listen(p, gone, DELETE) {
            continue;
        }
        let Some(_) = TEXTURES[i].paint(batch, shape.w, shape.h, true, |out| {
            shape.paint(out, atlas, x, y, remask)
        }) else {
            if old.target == 0 {
                home::unlisten(p, gone);
            }
            continue;
        };
        if old.target == 0 && !home::listen(p, draw, 25) {
            home::unlisten(p, gone);
            super::RETIRED = true;
            continue;
        }
        if tint != current {
            home::set(p, 29, tint);
        }
        ROWS[i] = Glass {
            target: p,
            epoch,
            region,
            pos: (x, y),
            sprite: Some(shape),
            opacity,
            original,
            tint,
        };
        home::invalidate(p);
        dirty |= 1 << region;
    }
    dirty
}

// DRAW_MAIN_END is after the native state fill and before the icon children.
// Firmware state changes must always find the original icon at child zero.
unsafe extern "C" fn draw(event: Obj) {
    if event.is_null() { return; }
    let target = platform::motion_event_object(event) as u32;
    for i in 0..ITEMS {
        let row = ROWS[i];
        if row.target == target {
            if let Some(sprite) = row.sprite {
                home::draw_glass(event, target, TEXTURES[i].handle(), sprite.w, sprite.h, sprite.scale);
            }
            break;
        }
    }
}
