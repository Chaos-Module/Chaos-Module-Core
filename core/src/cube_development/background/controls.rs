//! Controls only use the last independently filtered dial. They never read
//! from a display or from the control itself. No handles cross the Cube ABI.
use super::{components, display, home, platform, ptr, Descriptor, Obj, AREA, DELETE};
use core::sync::atomic::{AtomicU32, Ordering};
const ITEMS: usize = 20;
const MODES: [u32; 3] = [0, 2, 1];
static CHOICE: AtomicU32 = AtomicU32::new(3);
#[derive(Clone, Copy)]
struct Selector {
    root: u32,
    parent: u32,
    layer: u32,
    button: u32,
    track: u32,
    cells: [u32; 3],
    mode: u32,
    alpha: u32,
    hit: bool,
    x: i32,
    y: i32,
    // Glass backdrop for the selector bar.
    // `glass_view` is a background_image child of `track`; 0 when not set.
    // `glass_epoch` is the GENERATION value when it was last updated.
    glass_view: u32,
    glass_epoch: u32,
}
const NONE: Selector = Selector {
    root: 0,
    parent: 0,
    layer: 0,
    button: 0,
    track: 0,
    cells: [0; 3],
    mode: 3,
    alpha: 0,
    hit: false,
    x: -1,
    y: -1,
    glass_view: 0,
    glass_epoch: 0,
};
static mut BAR: Selector = NONE;
unsafe extern "C" fn selected(event: Obj) {
    let item = platform::motion_event_object(event) as u32;
    for i in 0..3 {
        if BAR.cells[i] == item && item != 0 {
            CHOICE.store(i as u32, Ordering::Release);
        }
    }
}
unsafe extern "C" fn removed(event: Obj) {
    let item = platform::motion_event_object(event) as u32;
    if BAR.layer == item {
        BAR.layer = 0;
        BAR.track = 0;
        BAR.cells = [0; 3];
        BAR.glass_view = 0;
    }
    if BAR.track == item {
        BAR.track = 0;
        BAR.cells = [0; 3];
        BAR.glass_view = 0;
    }
    if BAR.button == item {
        BAR.button = 0;
    }
    if BAR.root == item {
        BAR = NONE;
    }
}
unsafe fn release() {
    let old = BAR;
    BAR = NONE;
    CHOICE.store(3, Ordering::Release);
    if old.root == 0 {
        return;
    }
    // The layer is parented to old.parent (launcher panel content), not to root.
    // Deleting the layer removes track and all its children in one sweep.
    if old.layer != 0 && home::contains(old.parent, old.layer) {
        crate::motion::forget_tree(old.layer as Obj);
        platform::lvx_object_delete(old.layer as Obj);
    } else if old.track != 0 && home::contains(old.root, old.track) {
        crate::motion::forget_tree(old.track as Obj);
        platform::lvx_object_delete(old.track as Obj);
    }
    if home::contains(old.root, old.button) {
        home::unlisten(old.button, removed);
        if home::style(old.button, 95) == 0 {
            home::set(old.button, 95, old.alpha);
        }
        if old.hit {
            platform::lvx_object_add_flag(old.button as Obj, 2);
        }
    }
    home::unlisten(old.root, removed);
}
pub(super) unsafe fn selector(root: u32) {
    let mut b = home::style_button(root);
    let pending = CHOICE.swap(3, Ordering::AcqRel) as usize;
    if b != 0 && BAR.button == b && pending < 3 {
        // The system may recreate the complete panel on preference changes.
        home::select(MODES[pending]);
        return;
    }
    let pref = home::preference();
    let Some(index) = MODES.iter().position(|&m| m == pref) else {
        release();
        return;
    };
    if b == 0 || BAR.root != root || b != BAR.button || BAR.mode != pref || BAR.track == 0 {
        release();
        b = home::style_button(root);
        if b == 0 || !home::listen(root, removed, DELETE) {
            return;
        }
        BAR.root = root;
        if !home::listen(b, removed, DELETE) {
            release();
            return;
        }
        BAR.button = b;
        BAR.alpha = home::style(b, 95);
        BAR.hit = home::flags(b) & 2 != 0;
        let backend = components::backend();
        // 旧版 s541_launcher: ROOT = native::parent(grid) = launcher panel content（全屏）。
        // 新版 roots[0] 是 home_box_class，是 content 的子对象，高度仅为图标区域，
        // 会裁掉溢出边缘的控制条。将 LAYER 挂到 roots[0] 的父级（即 panel content）
        // 才能与旧版保持一致，避免 overflow clip。
        let layer_parent = {
            let p = home::parent(root);
            if p != 0 { p } else { root }
        };
        BAR.parent = layer_parent;
        let layer = {
            let obj = platform::object_create(layer_parent as Obj);
            if obj.is_null() {
                release();
                return;
            }
            platform::object_remove_styles(obj);
            platform::lv_obj_set_style_bg_opa(obj, 0, 0);
            platform::lvx_object_set_size(obj, chaos_ui::THEME.screen_w, chaos_ui::THEME.screen_h);
            platform::lvx_object_align(obj, platform::LV_ALIGN_TOP_LEFT, 0, 0);
            platform::lv_obj_clear_flag(obj, platform::LV_OBJ_FLAG_CLICKABLE | platform::LV_OBJ_FLAG_SCROLLABLE);
            platform::lvx_object_add_flag(obj, platform::LV_OBJ_FLAG_FLOATING | 0x8000);
            obj
        };
        BAR.layer = layer as u32;
        if !home::listen(BAR.layer, removed, DELETE) {
            platform::lvx_object_delete(layer);
            release();
            return;
        }
        let track = chaos_ui::floating::surface(
            &backend,
            layer,
            288,
            96,
            48,
            chaos_ui::THEME.surface,
            false,
        );
        if track.is_null() {
            platform::lvx_object_delete(layer);
            release();
            return;
        }
        platform::object_remove_styles(track);
        platform::lv_obj_set_style_bg_opa(track, 0, 0);
        BAR.track = track as u32;
        if !home::listen(BAR.track, removed, DELETE) {
            release();
            return;
        }
        platform::lvx_object_add_flag(track, platform::LV_OBJ_FLAG_FLOATING | 0x8000);
        // flush 回调：将指定范围从 CPU D-cache 写回，供 GPU 读取
        unsafe fn flush_buf(p: *const core::ffi::c_void, n: usize) {
            home::clean_buf(p.cast(), n);
        }
        let Some(cells) = chaos_ui::layout_selector(
            &backend,
            &components::image_backend(),
            flush_buf,
            track,
            index,
        ) else {
            release();
            return;
        };
        for i in 0..3 {
            if !home::listen(cells[i] as u32, selected, 4) {
                release();
                return;
            }
            BAR.cells[i] = cells[i] as u32;
        }
        BAR.mode = pref;
        home::set(b, 95, 0);
        platform::lv_obj_clear_flag(b as Obj, 2);
    }
    let hidden = home::flags(b) & 1 != 0;
    let track = BAR.track as Obj;
    if (home::flags(BAR.track) & 1 != 0) != hidden {
        if hidden {
            platform::lvx_object_add_flag(track, 1);
        } else {
            platform::lv_obj_clear_flag(track, 1);
        }
    }
    if hidden {
        return;
    }
    let (bx, by, w, h) = home::rect(b);
    let (rx, ry, _, _) = home::rect(root);
    let x = bx - rx + (w - 288) / 2;
    let y = by - ry + (h - 96) / 2 - 16;
    if x != BAR.x || y != BAR.y {
        platform::lvx_object_align(track, platform::LV_ALIGN_TOP_LEFT, x, y);
        BAR.x = x;
        BAR.y = y;
    }
    selector_glass(x, y);
}

/// Frosted backdrop for the s541 selector bar. Old Chaos rendered its bar
/// over a blurred, alpha-masked capture of the underlying desktop; here the
/// same effect reuses the independently filtered dial thumbnail that the
/// glass filter already publishes. No new capture path is introduced.
unsafe fn selector_glass(x: i32, y: i32) {
    let track = BAR.track;
    if track == 0 {
        return;
    }
    let Some((glass, epoch)) = super::glass_state() else {
        // No glass texture available: drop any stale backdrop so the bar
        // falls back to its plain surface colour instead of keeping pixels
        // from a scene that no longer exists.
        if BAR.glass_view != 0 {
            let view = BAR.glass_view;
            BAR.glass_view = 0;
            BAR.glass_epoch = 0;
            if home::contains(track, view) {
                home::unlisten(view, selector_glass_gone);
                crate::motion::forget_tree(view as Obj);
                platform::lvx_object_delete(view as Obj);
            }
        }
        return;
    };
    let geometry = (x, y, 288, 96);
    if BAR.glass_view != 0 && BAR.glass_epoch == epoch {
        return;
    }
    let tex = &mut *ptr::addr_of_mut!(SELECTOR_GLASS_TEX);
    let input = &*glass.cast::<[u32; AREA]>();
    let (w, h) = crop_selector(&mut tex.0, input, x, y);
    let image = &mut *ptr::addr_of_mut!(SELECTOR_GLASS_IMG);
    home::clean(ptr::addr_of!(image));
    image.publish(w, h, ptr::addr_of!(tex.0).cast());
    let src = ptr::addr_of!(image).cast();
    if BAR.glass_view == 0 {
        let view = (components::image_backend().create)(track as Obj, src);
        if view.is_null() || !home::listen(view as u32, selector_glass_gone, DELETE) {
            if !view.is_null() {
                platform::lvx_object_delete(view);
            }
            return;
        }
        BAR.glass_view = view as u32;
    } else {
        platform::lv_image_set_src(BAR.glass_view as Obj, src);
    }
    BAR.glass_epoch = epoch;
    platform::lvx_object_add_flag(BAR.glass_view as Obj, 0x40000);
}

unsafe extern "C" fn selector_glass_gone(_e: Obj) {
    BAR.glass_view = 0;
    BAR.glass_epoch = 0;
}

/// Crop the 84×120 dial thumbnail to the selector bar footprint at 1/8
/// resolution with a rounded-corner alpha mask, mirroring `crop()` semantics
/// for the bar's fixed 288×96 geometry.
unsafe fn crop_selector(
    out: &mut [u32; SELECTOR_CAP],
    input: &[u32; AREA],
    x: i32,
    y: i32,
) -> (usize, usize) {
    let w = 36usize;
    let h = 12usize;
    let radius = 48i32;
    for j in 0..h {
        for i in 0..w {
            let x0 = i as i32 * 8 + 4;
            let y0 = j as i32 * 8 + 4;
            let dx = x0 - x0.clamp(radius, 288 - radius);
            let dy = y0 - y0.clamp(radius, 96 - radius);
            let sx = (x + x0).clamp(0, 335) as usize / 4;
            let sy = (y + y0).clamp(0, 479) as usize / 4;
            let px = input[sy * 84 + sx];
            let a = if dx * dx + dy * dy <= radius * radius {
                px >> 24
            } else {
                0
            };
            out[j * w + i] = (px & 0xffffff) | (a << 24);
        }
    }
    (w, h)
}

#[derive(Clone, Copy)]
struct Glass {
    target: u32,
    view: u32,
    epoch: u32,
    region: u32,
    geometry: (i32, i32, i32, i32),
    original_opacity: u32,
    applied_opacity: u32,
}
const EMPTY: Glass = Glass {
    target: 0,
    view: 0,
    epoch: 0,
    region: 0,
    geometry: (0, 0, 0, 0),
    original_opacity: 0,
    applied_opacity: 0,
};
const CAP: usize = 42 * 18;
// Selector bar glass: 288×96 → 36×12 at 1/8 resolution per dimension.
const SELECTOR_CAP: usize = 36 * 12;
#[repr(align(64))]
struct Texture([u32; CAP]);
#[repr(align(64))]
struct SelectorGlass([u32; SELECTOR_CAP]);
static mut TEXTURES: [Texture; ITEMS] = [const { Texture([0; CAP]) }; ITEMS];
static mut IMAGES: [Descriptor; ITEMS] = [Descriptor([0; 7]); ITEMS];
static mut SELECTOR_GLASS_TEX: SelectorGlass = SelectorGlass([0; SELECTOR_CAP]);
static mut SELECTOR_GLASS_IMG: Descriptor = Descriptor([0; 7]);
static mut ROWS: [Glass; ITEMS] = [EMPTY; ITEMS];
unsafe extern "C" fn gone(e: Obj) {
    let id = platform::motion_event_object(e) as u32;
    for item in &mut *ptr::addr_of_mut!(ROWS) {
        if item.target == id {
            *item = EMPTY;
        }
        if item.view == id {
            item.view = 0;
        }
    }
}
unsafe fn drop_glass(i: usize) {
    let old = ROWS[i];
    ROWS[i] = EMPTY;
    if old.target == 0 {
        return;
    }
    home::unlisten(old.target, gone);
    if home::style(old.target, 29) == old.applied_opacity {
        home::set(old.target, 29, old.original_opacity);
    }
    if home::contains(old.target, old.view) {
        platform::lvx_object_delete(old.view as Obj);
    }
}
pub(super) unsafe fn clear() {
    release();
    for i in 0..ITEMS {
        drop_glass(i);
    }
}
fn crop(
    out: &mut [u32; CAP],
    input: &[u32; AREA],
    rect: (i32, i32, i32, i32),
    radius: i32,
) -> (usize, usize) {
    let (x, y, width, height) = rect;
    let w = (width as usize).div_ceil(8);
    let h = (height as usize).div_ceil(8);
    let radius = radius.clamp(0, width.min(height) / 2);
    for j in 0..h {
        for i in 0..w {
            let x0 = i as i32 * 8 + 4;
            let y0 = j as i32 * 8 + 4;
            let dx = x0 - x0.clamp(radius, width - radius);
            let dy = y0 - y0.clamp(radius, height - radius);
            let sx = (x + x0).clamp(0, 335) as usize / 4;
            let sy = (y + y0).clamp(0, 479) as usize / 4;
            let px = input[sy * 84 + sx];
            let a = if dx * dx + dy * dy <= radius * radius {
                px >> 24
            } else {
                0
            };
            out[j * w + i] = (px & 0xffffff) | (a << 24);
        }
    }
    (w, h)
}
unsafe fn collect(
    node: u32,
    nodes: &mut [u32; ITEMS],
    count: &mut usize,
    depth: u32,
    budget: &mut usize,
) {
    if node == 0 || depth == 0 || *count >= ITEMS || *budget == 0 {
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
        if home::button(p) {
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
    input: &[u32; AREA],
) -> u32 {
    let mut nodes = [0; ITEMS];
    let mut count = 0;
    let b = if flags & 32 != 0 {
        home::style_button(roots[0])
    } else {
        0
    };
    if b != 0 {
        nodes[0] = b;
        count = 1;
    }
    if flags & 16 != 0 {
        collect(roots[1], &mut nodes, &mut count, 5, &mut 96);
    }
    let mut dirty = 0;
    for i in 0..ITEMS {
        if ROWS[i].target != 0 && !nodes[..count].contains(&ROWS[i].target) {
            dirty |= 1 << ROWS[i].region;
            drop_glass(i);
        }
    }
    for &p in &nodes[..count] {
        let region = if p == b { 0 } else { 1 };
        let (rx, ry, _, _) = home::rect(roots[region]);
        let (x, y, w, h) = home::rect(p);
        let rect = (x - rx, y - ry, w, h);
        if !(16..=336).contains(&w) || !(16..=144).contains(&h) {
            continue;
        }
        let Some(i) = (0..ITEMS)
            .find(|&j| ROWS[j].target == p)
            .or_else(|| (0..ITEMS).find(|&j| ROWS[j].target == 0))
        else {
            break;
        };
        let old = ROWS[i];
        // A new system state may have its own backing opacity. Only restore
        // our own writes. The glass pixels retain their separate alpha.
        let current = home::style(p, 29);
        let original_opacity = if old.target != 0 && current == old.applied_opacity {
            old.original_opacity
        } else {
            current
        };
        let applied_opacity = (original_opacity.min(255) * active_opacity + 50) / 100;
        if old.epoch == epoch
            && old.geometry == rect
            && old.view != 0
            && current == old.applied_opacity
        {
            continue;
        }
        if old.target == 0 && !home::listen(p, gone, DELETE) {
            continue;
        }
        let (tw, th) = crop(&mut TEXTURES[i].0, input, rect, home::style(p, 12) as i32);
        home::clean(ptr::addr_of!(TEXTURES[i]));
        IMAGES[i].publish(tw, th, ptr::addr_of!(TEXTURES[i].0).cast());
        let src = ptr::addr_of!(IMAGES[i]).cast();
        let mut view = old.view as Obj;
        if view.is_null() {
            view = (components::image_backend().create)(p as Obj, src);
            if view.is_null() || !home::listen(view as u32, gone, DELETE) {
                if !view.is_null() {
                    platform::lvx_object_delete(view);
                }
                if old.target == 0 {
                    home::unlisten(p, gone);
                } else {
                    drop_glass(i);
                }
                continue;
            }
            display::fit_image(view, 2048);
        } else {
            platform::lv_image_set_src(view, src);
        }
        if applied_opacity != current {
            home::set(p, 29, applied_opacity);
        }
        ROWS[i] = Glass {
            target: p,
            view: view as u32,
            epoch,
            region: region as u32,
            geometry: rect,
            original_opacity,
            applied_opacity,
        };
        dirty |= 1 << region;
    }
    dirty
}
