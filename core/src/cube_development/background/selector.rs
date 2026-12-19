// SPDX-License-Identifier: Apache-2.0
//! Replace only the stock layout switch. The firmware owns the choice,
//! the launcher grid, its scrolling range, and every application icon.
use super::{components, display, home, pixels, platform, ptr, Batch, Obj, Texture, DELETE};
use core::sync::atomic::{AtomicU32, Ordering};
const MODES: [u32; 3] = [0, 2, 1];
static REQUEST: AtomicU32 = AtomicU32::new(3);
#[derive(Clone, Copy)]
struct Bar {
    root: u32,
    parent: u32,
    button: u32,
    layer: u32,
    track: u32,
    glass: u32,
    hits: [u32; 3],
    mode: u32,
    alpha: u32,
    clickable: bool,
    muted: bool,
    pos: Option<(i32, i32)>,
    moved: u32,
    attempt: Option<u32>,
}
const NONE: Bar = Bar {
    root: 0,
    parent: 0,
    button: 0,
    layer: 0,
    track: 0,
    glass: 0,
    hits: [0; 3],
    mode: 3,
    alpha: 0,
    clickable: false,
    muted: false,
    pos: None,
    moved: 0,
    attempt: None,
};
static mut BAR: Bar = NONE;
static mut BACK: Texture = Texture::EMPTY;
static mut SAMPLE: [u32; 72 * 24] = [0; 72 * 24];

unsafe extern "C" fn choose(event: Obj) {
    let id = platform::motion_event_object(event) as u32;
    for i in 0..3 {
        if id != 0 && BAR.hits[i] == id && BAR.mode != MODES[i] {
            REQUEST.store(i as u32, Ordering::Release);
        }
    }
}
unsafe extern "C" fn gone(event: Obj) {
    let id = platform::motion_event_object(event) as u32;
    // A sibling overlay may outlive the home box. Only invalidate handles
    // here. The next UI-owner poll removes any surviving sibling.
    if id == BAR.root {
        BAR.root = 0;
        BAR.button = 0;
        REQUEST.store(3, Ordering::Release);
    }
    if id == BAR.parent {
        BAR.parent = 0;
        BAR.layer = 0;
        BAR.root = 0;
        BAR.button = 0;
    }
    if id == BAR.button {
        BAR.button = 0;
    }
    if id == BAR.layer {
        BAR.layer = 0;
    }
    if id == BAR.track || BAR.layer == 0 {
        BAR.track = 0;
        BAR.hits = [0; 3];
    }
    if BAR.glass != 0 && (id == BAR.glass || BAR.track == 0) {
        BAR.glass = 0;
        super::RETIRED = true;
    }
    for i in 0..3 {
        if id == BAR.hits[i] {
            BAR.hits[i] = 0;
        }
    }
}
pub(super) unsafe fn release() {
    let old = BAR;
    BAR = NONE;
    if old.glass != 0 {
        // The callback may see an already cleared BAR. Defer the 288x96
        // buffer until the next owner tick has observed an idle GPU.
        super::RETIRED = true;
    }
    REQUEST.store(3, Ordering::Release);
    if old.parent != 0 {
        if old.parent != old.root { home::unlisten(old.parent, gone); }
        if home::contains(old.parent, old.layer) {
            platform::lvx_object_delete(old.layer as Obj);
        }
    }
    if old.root != 0 {
        home::unlisten(old.root, gone);
        if home::contains(old.root, old.button) {
            home::unlisten(old.button, gone);
            if old.muted {
                if home::style(old.button, 95) == 0 {
                    home::set(old.button, 95, old.alpha);
                }
                if old.clickable {
                    platform::lvx_object_add_flag(old.button as Obj, 2);
                }
            }
        }
    }
}
pub(super) unsafe fn retire(batch: &mut Batch) -> bool {
    BAR.glass != 0 || (&mut *ptr::addr_of_mut!(BACK)).retire(batch)
}
unsafe fn mount(root: u32, button: u32, index: usize) -> bool {
    let parent = home::selector_parent(root);
    if parent == 0 || (parent != root && !home::contains(parent, root)) || !home::listen(root, gone, DELETE) {
        return false;
    }
    BAR.root = root;
    if parent != root && !home::listen(parent, gone, DELETE) {
        return false;
    }
    BAR.parent = parent;
    if !home::listen(button, gone, DELETE) {
        return false;
    }
    BAR.button = button;
    BAR.alpha = home::style(button, 95);
    BAR.clickable = home::flags(button) & 2 != 0;
    let backend = components::backend();
    for (w, h) in [(crate::ui::SCREEN_W, crate::ui::SCREEN_H), (288, 96)] {
        let first = BAR.layer == 0;
        let container = if first { parent } else { BAR.layer };
        let view = chaos_ui::floating::surface(&backend, container as Obj, w, h, 0, 0, false);
        if view.is_null() {
            return false;
        }
        if first {
            BAR.layer = view as u32;
        } else {
            BAR.track = view as u32;
        }
        if !home::listen(view as u32, gone, DELETE) {
            return false;
        }
        platform::lv_obj_set_style_bg_opa(view, 0, 0);
        platform::lvx_object_add_flag(view, platform::LV_OBJ_FLAG_FLOATING | 0x8000);
        if first {
            platform::lvx_object_align(view, platform::LV_ALIGN_TOP_LEFT, 0, 0);
        }
    }
    unsafe fn flush(p: *const core::ffi::c_void, n: usize) {
        home::clean_buf(p.cast(), n)
    }
    let Some(hits) = chaos_ui::layout_selector(
        &backend,
        &components::image_backend(),
        flush,
        BAR.track as Obj,
        index,
    ) else {
        return false;
    };
    for (i, cell) in hits.into_iter().enumerate() {
        if !home::listen(cell as u32, choose, 4) || !home::listen(cell as u32, gone, DELETE) {
            return false;
        }
        BAR.hits[i] = cell as u32;
    }
    BAR.mode = MODES[index];
    BAR.muted = true;
    true
}
pub(super) unsafe fn follow(now: u32) {
    let (b, t) = (BAR.button, BAR.track);
    if b == 0 || t == 0 || BAR.parent == 0 {
        return;
    }
    let hidden = home::flags(b) & 1 != 0;
    if hidden != (home::flags(t) & 1 != 0) {
        if hidden {
            platform::lvx_object_add_flag(t as Obj, 1);
        } else {
            platform::lv_obj_clear_flag(t as Obj, 1);
        }
    }
    if hidden {
        return;
    }
    let Some(pos) = home::selector_anchor(b, BAR.parent) else {
        return;
    };
    if BAR.pos != Some(pos) {
        platform::lvx_object_align(t as Obj, platform::LV_ALIGN_TOP_LEFT, pos.0, pos.1);
        BAR.pos = Some(pos);
        BAR.moved = now;
    }
}
pub(super) unsafe fn poll(root: u32, now: u32, batch: &mut Batch) -> bool {
    let button = home::style_button(root);
    let choice = REQUEST.swap(3, Ordering::AcqRel) as usize;
    if button == 0 {
        release();
        return false;
    }
    if button == BAR.button && choice < 3 && home::preference() != MODES[choice] {
        home::select(MODES[choice]);
        return true;
    }
    let pref = home::preference();
    let Some(index) = MODES.iter().position(|&mode| mode == pref) else {
        release();
        return false;
    };
    let hits = BAR.hits;
    if BAR.root != root
        || BAR.button != button
        || BAR.parent != home::selector_parent(root)
        || BAR.mode != pref
        || BAR.track == 0
        || hits.contains(&0)
    {
        release();
        if !mount(root, button, index) {
            release();
            return false;
        }
    }
    let alpha = home::style(button, 95);
    if alpha != 0 {
        BAR.alpha = alpha;
        home::set(button, 95, 0);
    }
    if home::flags(button) & 2 != 0 {
        BAR.clickable = true;
        platform::lv_obj_clear_flag(button as Obj, 2);
    }
    follow(now);
    if BAR.glass == 0 && home::flags(button) & 1 == 0 && home::stable() {
        if let Some((x, y)) = BAR.pos {
            if (0..=crate::ui::SCREEN_W - 288).contains(&x)
                && (-95..crate::ui::SCREEN_H).contains(&y)
                && now.wrapping_sub(BAR.moved) >= 160
                && home::rect(BAR.parent).1 == 0
                && BAR.attempt.is_none_or(|last| now.wrapping_sub(last) >= 500)
            {
                BAR.attempt = Some(now);
                install_glass(x as usize, y.clamp(0, crate::ui::SCREEN_H - 96) as usize, batch);
            }
        }
    }
    false
}
unsafe fn install_glass(x: usize, y: usize, batch: &mut Batch) {
    let Some(source) = super::backdrop() else {
        return;
    };
    let sample = &mut *ptr::addr_of_mut!(SAMPLE);
    pixels::strip(source, x, y, sample);
    let Some(src) = (&mut *ptr::addr_of_mut!(BACK)).paint(batch, 288, 96, true, |out| {
        if let Ok(frame) = out.try_into() {
            chaos_ui::selector_glass(sample, frame);
        }
    }) else {
        return;
    };
    let view = (components::image_backend().create)(BAR.track as Obj, src as _);
    if view.is_null() {
        super::RETIRED = true;
        return;
    }
    if !home::listen(view as u32, gone, DELETE) {
        platform::lvx_object_delete(view);
        super::RETIRED = true;
        return;
    }
    BAR.glass = view as u32;
    display::fit_image(view, 256);
}
