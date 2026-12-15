// SPDX-License-Identifier: Apache-2.0
//! The moving launcher panel is a window onto a screen-sized
//! immutable texture. Drawing must never request a snapshot or run Cube code.
use super::super::{data_range, home};
use super::{fw, platform};
use crate::generated_symbols::SYMBOLS;
#[cfg(not(chaos_p67_v4))]
use crate::cube_runtime;
use core::{ffi::c_void, mem::transmute, ptr};

const DRAW_MAIN_END: u32 = 25;
const SCREEN: [i32; 4] = [0, 0, 335, 479];
#[derive(Clone, Copy)]
struct Binding {
    root: u32,
    texture: u32,
    owner: u32,
}
static mut BINDING: Option<Binding> = None;

#[cfg(not(chaos_p67_v4))]
pub(super) unsafe fn uses(grid: u32) -> bool {
    BINDING.is_some_and(|b| grid != 0 && fw::parent(grid) == b.root)
}

/// Called by the scene owner, after publication. A listener on the root
/// survives a grid rebuild. Recheck the native scroll descriptor separately.
pub(crate) unsafe fn bind(root: u32, owner: u32, texture: u32) -> bool {
    let grid = fw::launcher();
    if grid == 0 || fw::parent(grid) != root || texture == 0 {
        return false;
    }
    if let Some(b) = BINDING {
        if b.root != root || b.owner != owner {
            return false;
        }
    } else if !home::listen(root, draw, DRAW_MAIN_END) {
        return false;
    }
    let changed = BINDING.is_none_or(|b| b.texture != texture);
    BINDING = Some(Binding {
        root,
        owner,
        texture,
    });
    // Only v3 hands scrolling off to a private screenshot. The v4 panel
    // stays mounted, so the draw listener must leave navigation untouched.
    #[cfg(not(chaos_p67_v4))]
    if !fw::watch_entry(grid) || !fw::position_bound(grid) {
        detach(root, false);
        return false;
    }
    if changed {
        invalidate(root);
    }
    true
}

/// Crossing a screen edge is handled by the draw callback even when the
/// display is busy. The caller separately checks the display queue.
pub(crate) unsafe fn sampling(root: u32) -> bool {
    #[cfg(chaos_p67_v4)]
    {
        let grid = fw::launcher();
        if grid == 0 || fw::parent(grid) != root || !matches!(fw::mode(grid), 1..=3) {
            return false;
        }
    }
    BINDING.is_some_and(|b| b.root == root)
        && !home::launcher_still()
        && home::flags(root) & 1 == 0
        && (1..480).contains(&home::rect(root).1)
}

pub(crate) unsafe fn present(root: u32, texture: u32) {
    if let Some(b) = BINDING {
        if b.root == root && texture != 0 && b.texture != texture {
            BINDING = Some(Binding { texture, ..b });
            invalidate(root);
        }
    }
}

unsafe fn invalidate(root: u32) {
    let f: unsafe extern "C" fn(u32) = transmute(SYMBOLS.surface_invalidate);
    f(root);
}

pub(crate) unsafe fn detach(root: u32, deleting: bool) {
    if BINDING.is_none_or(|b| b.root != root) {
        return;
    }
    BINDING = None;
    if !deleting {
        home::unlisten(root, draw);
        invalidate(root);
        #[cfg(not(chaos_p67_v4))]
        if !super::active() {
            fw::stop_watch();
        }
    }
}

/// Only the watched scroll owner may take this path. In particular a
/// bubbled icon scroll does not own a transition, nor does a stale Cube.
#[cfg(not(chaos_p67_v4))]
pub(super) unsafe fn begin(grid: u32, event: u32) -> bool {
    let Some(b) = BINDING else { return false };
    uses(grid)
        && cube_runtime::live_owner(b.owner)
        && super::super::power() == 2
        && matches!(fw::mode(grid), 1..=3)
        && home::flags(b.root) & 1 == 0
        && fw::is_position_begin(grid, event)
}

unsafe extern "C" fn draw(event: *mut c_void) {
    let Some(b) = BINDING else { return };
    if event.is_null() || platform::lv_event_get_code(event) != DRAW_MAIN_END {
        return;
    }
    let e = event.cast::<u32>();
    if e.read() != b.root || e.add(1).read() != b.root {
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
    if !data_range(page as usize, 64) {
        return;
    }
    for rect in [SCREEN, bounds(b.root), bounds(page)] {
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
    submit(layer, image.as_ptr(), SCREEN.as_ptr());
    clip.write(saved);
}

unsafe fn bounds(obj: u32) -> [i32; 4] {
    ptr::read_volatile((obj + 0x1c) as *const [i32; 4])
}
