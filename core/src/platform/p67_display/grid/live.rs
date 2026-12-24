// SPDX-License-Identifier: Apache-2.0
//! Each moving panel is a window onto a screen-sized
//! immutable texture. Drawing must never request a snapshot or run Cube code.
use super::super::{data_range, home};
use super::{fw, platform};
#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
use crate::cube_runtime;
use crate::generated_symbols::SYMBOLS;
use core::{ffi::c_void, mem::transmute, ptr};

const DRAW_MAIN_END: u32 = 25;
use crate::ui::{SCREEN_H as H, SCREEN_W as W};
const SCREEN: [i32; 4] = [0, 0, W - 1, H - 1];
#[derive(Clone, Copy)]
struct Binding {
    root: u32,
    texture: u32,
    owner: u32,
    live: bool,
}
static mut BINDINGS: [Option<Binding>; 5] = [None; 5];

// Exchange only exact preview pairs before draw. The battery follows
// this scroll using the published frame. Dial sampling stays on the UI tick.
static mut PANELS: [u32; 5] = [0; 5];
unsafe extern "C" fn scroll(event: *mut c_void) {
    if event.is_null() {
        return;
    }
    let e = event.cast::<u32>();
    let panel = e.read();
    if panel == 0 || e.add(1).read() != panel {
        return;
    }
    let code = platform::lv_event_get_code(event);
    if !matches!(code, 9 | 11 | 12 | 36) {
        return;
    }
    for i in 1..=3 {
        if PANELS[i] != panel {
            continue;
        }
        if code == 36 {
            PANELS[i] = 0;
            continue;
        }
        let Some(binding) = BINDINGS[i] else { continue };
        let root = binding.root;
        if home::parent(home::parent(root)) == panel
            && super::super::power() == 2
            && crate::cube_runtime::live_owner(binding.owner)
        {
            if home::flags(root) & 1 != 0 && !reveal(i, root) {
                continue;
            }
            #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
            if i == 1 && binding.live {
                crate::cube_development::background::follow_battery(root);
            }
        }
    }
}

unsafe fn watch_panel(i: usize, root: u32) {
    if !(1..=3).contains(&i) || (cfg!(chaos_p67_v4) && i != 3) || (cfg!(chaos_p65) && i == 1) {
        return;
    }
    let panel = home::parent(home::parent(root));
    if panel == PANELS[i] {
        return;
    }
    unwatch(i);
    if panel != 0
        && home::object(panel)
        && ((&*ptr::addr_of!(PANELS)).contains(&panel) || home::listen(panel, scroll, 0))
    {
        PANELS[i] = panel;
    }
}
unsafe fn unwatch(i: usize) {
    let panel = core::mem::take(&mut PANELS[i]);
    if panel != 0 && !(&*ptr::addr_of!(PANELS)).contains(&panel) {
        home::unlisten(panel, scroll);
    }
}

/// Stock side panels may hide their interactive root behind a baked preview.
/// Reveal only the matching sibling during a partial reveal. Native scroll-end
/// retains ownership of the two objects and of the preview allocation.
unsafe fn reveal(i: usize, root: u32) -> bool {
    let (x, y, w, h) = home::rect(root);
    if w != W
        || h != H
        || x.unsigned_abs() >= W as u32
        || y.unsigned_abs() >= H as u32
        || (x == 0 && y == 0)
    {
        return false;
    }
    if home::flags(root) & 1 != 0 {
        let Some((image, _)) = home::preview(i, root) else {
            return false;
        };
        if home::flags(image) & 1 != 0 || home::rect(image) != (x, y, w, h) {
            return false;
        }
        platform::lv_obj_clear_flag(root as _, 1);
        platform::lvx_object_add_flag(image as _, 1);
    }
    true
}

#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
pub(super) unsafe fn uses(grid: u32) -> bool {
    BINDINGS[0].is_some_and(|b| grid != 0 && fw::parent(grid) == b.root)
}

/// Called by the scene owner, after publication. A listener on the root
/// survives a grid rebuild. Recheck the native scroll descriptor separately.
pub(crate) unsafe fn bind(i: usize, root: u32, owner: u32, texture: u32, live: bool) -> bool {
    let grid = if i == 0 { fw::launcher() } else { 0 };
    if texture == 0 || root == 0 || (i == 0 && (grid == 0 || fw::parent(grid) != root)) {
        return false;
    }
    if let Some(b) = BINDINGS[i] {
        if b.root != root || b.owner != owner || b.live != live {
            return false;
        }
    } else if !home::listen(root, draw, DRAW_MAIN_END) {
        return false;
    }
    let changed = BINDINGS[i].is_none_or(|b| b.texture != texture);
    BINDINGS[i] = Some(Binding {
        root,
        owner,
        texture,
        live,
    });
    if live { watch_panel(i, root); }
    // Only v3 hands scrolling off to a private screenshot. The v4 panel
    // stays mounted, so the draw listener must leave navigation untouched.
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    if i == 0 && (!fw::watch_entry(grid) || !fw::position_bound(grid)) {
        detach(i, root, false);
        return false;
    }
    if changed {
        invalidate(root);
    }
    true
}

/// Crossing a screen edge is handled by the draw callback even when the
/// display is busy. The caller separately checks the display queue.
pub(crate) unsafe fn sampling(i: usize, root: u32) -> bool {
    if BINDINGS[i].is_none_or(|b| b.root != root) {
        return false;
    }
    if i != 0 {
        return reveal(i, root);
    }
    #[cfg(any(chaos_p67_v4, chaos_p65))]
    {
        let grid = fw::launcher();
        if grid == 0 || fw::parent(grid) != root || !matches!(fw::mode(grid), 1..=3) {
            return false;
        }
    }
    !home::launcher_still() && home::flags(root) & 1 == 0 && (1..H).contains(&home::rect(root).1)
}

pub(crate) unsafe fn present(i: usize, root: u32, texture: u32) {
    if let Some(b) = BINDINGS[i] {
        if b.root == root && texture != 0 && b.texture != texture {
            BINDINGS[i] = Some(Binding { texture, ..b });
            invalidate(root);
        }
    }
}

unsafe fn invalidate(root: u32) {
    let f: unsafe extern "C" fn(u32) = transmute(SYMBOLS.surface_invalidate);
    f(root);
}

pub(crate) unsafe fn detach(i: usize, root: u32, deleting: bool) {
    if BINDINGS[i].is_none_or(|b| b.root != root) {
        return;
    }
    BINDINGS[i] = None;
    unwatch(i);
    if !deleting {
        home::unlisten(root, draw);
        invalidate(root);
        #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
        if i == 0 && !super::active() {
            fw::stop_watch();
        }
    }
}

/// Only the watched scroll owner may take this path. In particular a
/// bubbled icon scroll does not own a transition, nor does a stale Cube.
#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
pub(super) unsafe fn begin(grid: u32, event: u32) -> bool {
    let Some(b) = BINDINGS[0] else { return false };
    uses(grid)
        && cube_runtime::live_owner(b.owner)
        && super::super::power() == 2
        && matches!(fw::mode(grid), 1..=3)
        && home::flags(b.root) & 1 == 0
        && fw::is_position_begin(grid, event)
}

unsafe extern "C" fn draw(event: *mut c_void) {
    if event.is_null() || platform::lv_event_get_code(event) != DRAW_MAIN_END {
        return;
    }
    let e = event.cast::<u32>();
    let root = e.read();
    let Some(b) = (&*ptr::addr_of!(BINDINGS))
        .iter()
        .copied()
        .flatten()
        .find(|b| b.root == root)
    else {
        return;
    };
    if e.add(1).read() != b.root {
        return;
    }
    let layer = e.add(4).read();
    if !data_range(layer as usize, 120) {
        return;
    }
    let clip = (layer + 24) as *mut [i32; 4];
    let saved = clip.read();
    let mut window = saved;
    // LVGL areas have inclusive endpoints. Preserve a narrower damage
    // rectangle and intersect both moving containers, including overscroll.
    let page = home::parent(b.root);
    // P65 also uses top-level activity views for the control centre
    // and launcher. The identity check has already matched their page.
    if page == 0 && !BINDINGS[4].is_some_and(|item| item.root == root)
        && !(cfg!(chaos_p65) && BINDINGS[..2].iter().flatten().any(|item| item.root == root))
    {
        return;
    }
    if page != 0 && !data_range(page as usize, 64) {
        return;
    }
    for rect in [
        SCREEN,
        bounds(b.root),
        if page == 0 { SCREEN } else { bounds(page) },
    ] {
        window[0] = window[0].max(rect[0]);
        window[1] = window[1].max(rect[1]);
        window[2] = window[2].min(rect[2]);
        window[3] = window[3].min(rect[3]);
    }
    if window[0] > window[2] || window[1] > window[3] {
        return;
    }
    let init: unsafe extern "C" fn(*mut u32) = transmute(SYMBOLS.surface_image_init);
    let submit: unsafe extern "C" fn(u32, *const u32, *const i32) =
        transmute(SYMBOLS.surface_draw_image);
    let mut image = [0u32; 28];
    init(image.as_mut_ptr());
    image[7] = b.texture;
    // The firmware copies both the descriptor and the current clip into
    // its draw task before returning. The source remains in the GPU ring.
    clip.write(window);
    // A frozen image follows its panel. A live view is a moving window
    // onto the dial and therefore keeps the screen origin.
    let dest = if b.live { SCREEN } else { bounds(root) };
    submit(layer, image.as_ptr(), dest.as_ptr());
    clip.write(saved);
}

unsafe fn bounds(obj: u32) -> [i32; 4] {
    ptr::read_volatile((obj + 0x1c) as *const [i32; 4])
}
