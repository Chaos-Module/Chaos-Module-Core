// SPDX-License-Identifier: Apache-2.0
//! Drive the production pointer handler with timestamped input samples.
use core::{ffi::c_void, ptr};
use chaos_ui::motion::{Spring, ONE};

#[path = "../core/src/navigation/touch_back.rs"]
mod touch_back;

mod agreement { pub fn accepted() -> bool { true } }
mod cube_management { pub const PAGE_ID: u16 = 2; }
mod core_pages { pub const TOOLS_ID: u16 = 1; }
mod cube_pages { pub fn can_drag_to_parent() -> bool { true } }
mod motion {
    pub fn reduced_motion() -> bool { false }
    pub fn in_tree(_: *mut core::ffi::c_void, _: *mut core::ffi::c_void) -> bool { false }
    pub fn cancel_tap() {}
}
mod platform {
    use super::*;
    pub fn motion_event_object(_: *mut c_void) -> *mut c_void { 1 as _ }
    pub fn lv_event_get_code(e: *mut c_void) -> u32 { e as u32 }
    pub unsafe fn touch_point(_: *mut c_void) -> Option<(i32, i32)> { Some(POINT) }
    pub unsafe fn motion_milliseconds() -> Option<u32> { NOW }
    pub fn lvx_object_add_flag(_: *mut c_void, _: u32) {}
}
struct Descriptor { page_id: u16 }
#[derive(Clone, Copy)]
struct Layer { canvas: *mut c_void }
#[derive(Clone, Copy)]
struct Page { descriptor: *const Descriptor, layer: Layer }
struct Route;
impl Route {
    fn going_forward(&self) -> bool { false }
    fn spring(&self) -> Spring { Spring::new(ONE) }
    unsafe fn follow_drag(&mut self, _: i32) { PAINTS += 1; }
    unsafe fn release_drag(&mut self, back: bool, velocity: i32) { RELEASE = Some((back,velocity)); }
}
const DEPTH: usize = 1;
const PRESS_LOCK: u32 = 0x2000;
static mut STACK: [Page; 2] = [Page {
    descriptor: &Descriptor { page_id: 1 }, layer: Layer { canvas: 1 as _ }
}; 2];
static mut SWIPE_EDGE: *mut c_void = ptr::null_mut();
static mut TRANSITION: Option<Route> = None;
static mut FOLLOW_UP: Option<()> = None;
static mut PENDING: Option<()> = None;
static mut POINT: (i32,i32) = (0,0);
static mut NOW: Option<u32> = None;
static mut PAINTS: usize = 0;
static mut RELEASE: Option<(bool,i32)> = None;
unsafe fn start_transition(_: bool, _: Option<u32>) -> bool { TRANSITION = Some(Route); true }
fn show_layers(_: bool) { unreachable!() }

#[test]
fn only_real_motion_renews_priority_and_stationary_samples_still_reset_fling() {
    unsafe {
        NOW = Some(u32::MAX - 40);
        assert!(touch_back::pointer_event(1 as _));
        assert!(touch_back::recent_input());
        NOW = Some(u32::MAX - 20);
        POINT = (48, 0);
        assert!(touch_back::pointer_event(2 as _));
        assert!(touch_back::tracking());
        NOW = Some(65);
        assert!(touch_back::pointer_event(2 as _));
        assert!(touch_back::recent_input());
        NOW = Some(90);
        assert!(touch_back::pointer_event(2 as _));
        assert!(!touch_back::recent_input());
        assert!(PAINTS == 1);
        assert!(touch_back::pointer_event(8 as _));
        assert!(matches!(RELEASE, Some((false, 0))));
        assert!(!touch_back::owns_pointer());

        TRANSITION = None;
        POINT = (0, 0);
        assert!(touch_back::pointer_event(1 as _));
        POINT = (1, 25);
        assert!(touch_back::pointer_event(2 as _));
        assert!(!touch_back::recent_input());
        assert!(!touch_back::tracking());
        touch_back::cancel();

        POINT = (0, 0);
        assert!(touch_back::pointer_event(1 as _));
        NOW = Some(210);
        assert!(!touch_back::recent_input());
        POINT = (15, 0);
        assert!(touch_back::pointer_event(2 as _));
        assert!(touch_back::recent_input());
        NOW = Some(226);
        POINT = (62, 0);
        assert!(touch_back::pointer_event(2 as _));
        assert!(touch_back::pointer_event(8 as _));
        assert!(matches!(RELEASE, Some((true, v)) if v < 0));
        assert!(!touch_back::recent_input());

        TRANSITION = None;
        NOW = None;
        assert!(touch_back::pointer_event(1 as _));
        assert!(!touch_back::recent_input());
        touch_back::cancel();
    }
}
