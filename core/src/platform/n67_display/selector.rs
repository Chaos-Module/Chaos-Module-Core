// SPDX-License-Identifier: Apache-2.0
//! The shared three-choice component supplies both graphics and hit areas.
//! Keep the original button as the firmware's scroll anchor.
use super::*;
use home::{flags, listen, parent, rect, unlisten};
const MODES: [u8; 3] = [0, 2, 1];
static mut TRACK: u32 = 0;
static mut BUTTON: u32 = 0;
static mut ALPHA: u32 = 0;
static mut CHOICE: u8 = 3;
static mut WANT: u8 = 3;
static mut HITS: [u32; 3] = [0; 3];
static mut ART: u32 = 0;
static mut LAST: (i32, i32) = (i32::MIN, i32::MIN);
unsafe extern "C" fn gone(e: *mut c_void) {
    let p = platform::motion_event_object(e) as u32;
    if p == TRACK {
        TRACK = 0;
        HITS = [0; 3]
    }
    if p == BUTTON {
        BUTTON = 0
    }
}
unsafe extern "C" fn pressed(e: *mut c_void) {
    let p = platform::motion_event_object(e) as u32;
    if let Some(i) = (&*ptr::addr_of!(HITS)).iter().position(|&o| o == p) {
        WANT = MODES[i]
    }
}
unsafe fn style(p: u32, prop: u32) -> u32 {
    let get: unsafe extern "C" fn(u32, u32, u32) -> u32 = transmute(S.style_get);
    get(p, 0, prop)
}
pub(super) unsafe fn release() {
    if BUTTON != 0 {
        home::unlisten(BUTTON, gone);
        if style(BUTTON, 96) == 0 {
            platform::style(BUTTON as _, 96, ALPHA, 0)
        }
        BUTTON = 0
    }
    if TRACK != 0 {
        let p = TRACK;
        unlisten(p, gone);
        TRACK = 0;
        platform::lvx_object_delete(p as _);
    }
    if ART != 0 {
        home::drop_image(ART);
        platform::unary(S.user_free, ART as _);
        ART = 0
    }
    HITS = [0; 3];
    LAST = (i32::MIN, i32::MIN);
    WANT = 3;
}
pub(super) unsafe fn poll(button: u32, root: u32) {
    if WANT < 3 {
        let target = WANT;
        WANT = 3;
        let set: unsafe extern "C" fn(u32, u32) -> bool = transmute(S.launcher_choose);
        if set(target as u32, 1) {
            release()
        }
        return;
    }
    let choice = (S.launcher_choice as *const u8).read_volatile();
    if TRACK == 0 || BUTTON != button || CHOICE != choice || parent(TRACK) != root {
        release();
        let Some(index) = MODES.iter().position(|&m| m == choice) else {
            return;
        };
        if !is(button, 0x2c68da18) || parent(button) != root || !listen(button, gone, 35) {
            return;
        }
        BUTTON = button;
        ALPHA = style(button, 96);
        let backend = crate::components::backend();
        let p = chaos_ui::floating::surface(&backend, root as _, 288, 96, 0, 0, false);
        if p.is_null() {
            release();
            return;
        }
        if !listen(p as _, gone, 35) {
            platform::lvx_object_delete(p);
            release();
            return;
        }
        TRACK = p as u32;
        CHOICE = choice;
        platform::lvx_object_add_flag(p, platform::LV_OBJ_FLAG_FLOATING);
        platform::lv_obj_set_style_bg_opa(p, 0, 0);
        let alloc: unsafe extern "C" fn(u32, u32) -> u32 = transmute(S.user_memalign);
        ART = alloc(64, 64 + 288 * 96 * 4);
        if ART == 0 {
            release();
            return;
        }
        let pixels = &mut *((ART + 64) as *mut [u8; 288 * 96 * 4]);
        if !chaos_ui::selector_artwork(index, pixels) {
            release();
            return;
        }
        for px in pixels.chunks_exact_mut(4) {
            let a = px[3] as u32;
            if a > 0 && a < 255 {
                for c in &mut px[..3] {
                    *c = ((*c as u32 * 255 / a).min(255)) as u8
                }
            }
        }
        (ART as *mut [u32; 3]).write([5 | 288 << 10 | 96 << 21, 288 * 96 * 4, ART + 64]);
        home::clean(ART as *const u32);
        let Some(hits) =
            chaos_ui::selector_controls(&backend, &crate::components::image_backend(), p, ART as _)
        else {
            release();
            return;
        };
        for (i, hit) in hits.into_iter().enumerate() {
            if !listen(hit as _, pressed, 7) {
                release();
                return;
            }
            HITS[i] = hit as u32;
        }
        platform::style(button as _, 96, 0, 0);
    }
    let (x, y, w, h) = rect(button);
    let (a, b, _, _) = rect(root);
    let pos = (x + w / 2 - 144 - a, y + h / 2 - 48 - b);
    if pos != LAST {
        LAST = pos;
        platform::lvx_object_align(TRACK as _, 1, pos.0, pos.1)
    }
    if flags(button) & 1 != flags(TRACK) & 1 {
        if flags(button) & 1 != 0 {
            platform::lvx_object_add_flag(TRACK as _, 1)
        } else {
            platform::lv_obj_clear_flag(TRACK as _, 1)
        }
    }
}
