// SPDX-License-Identifier: Apache-2.0
//! .190 LVGL8 presentation adapter. No native pointers cross the Cube boundary.
use crate::{
    cube_intake, cube_runtime,
    generated_symbols::SYMBOLS as S,
    platform::{
        self, live_record,
        n67_view::{coord, is},
        p67_memory::{half, ram, readable, word},
        p67_transitions as activity,
    },
};
use core::{ffi::c_void, mem::transmute, ptr};
pub(crate) mod grid;
mod home;
mod layout_button;
pub(crate) mod scene;
mod selector;
#[path = "p67_display/theme.rs"]
pub(crate) mod theme;
mod trim;
fn data_range(p: usize, n: usize) -> bool {
    p & 3 == 0 && ram(p as u32, n as u32)
}
fn resource_range(p: u32, n: usize) -> bool {
    readable(p, n as u32)
}
unsafe fn seek(fd: i32, n: u32) -> bool {
    let f: unsafe extern "C" fn(i32, i64, u32) -> i64 = transmute(S.capture_lseek);
    f(fd, n as i64, 0) == n as i64
}
unsafe fn frame_idle() -> bool {
    // lv_refr.c rejects invalidation from a render event, including cover checks.
    let display = word(S.display_default_slot as u32, 0);
    live_record(display, 44)
        && word(display, 40) & 4 == 0
        && cube_runtime::is_ui_owner()
        && !crate::navigation::pending()
        && !crate::cube_pages::transitioning()
}
unsafe fn power() -> u32 {
    if frame_idle() && activity::top_page() != 0 {
        2
    } else {
        0
    }
}
unsafe fn launcher_root() -> *mut c_void {
    home::parent(home::grid()) as _
}
unsafe fn permitted(owner: u32) -> bool {
    cube_runtime::service_owner(owner)
        && cube_runtime::owner_index(owner).is_some_and(|i| cube_intake::service_role(i) == 3)
}
pub(crate) unsafe fn poll() {
    if frame_idle() {
        theme::tick();
        grid::poll();
        scene::poll()
    }
}
