// SPDX-License-Identifier: Apache-2.0
//! Exercise the real tray animation and screenshot gate on a mock system layer.
#![allow(dead_code, unused_variables)]
use std::{
    ffi::c_void,
    ptr::{self, null_mut},
};
type Obj = *mut c_void;
const FLOAT: u32 = 1;
const HIT_TEST: u32 = 19;
#[path = "../core/src/cube_development/dot/fan.rs"]
mod fan;
#[derive(Default)]
struct Ring {
    root: Obj,
}
impl Ring {
    fn show_marks(&self, _: &(), _: bool) {}
}
#[derive(Default)]
struct Dot {
    grip: Option<()>,
    visible: bool,
    owner: u32,
    fan: fan::State,
    ring: Ring,
    panel: Obj,
    buttons: [Obj; 3],
    toast: Obj,
    active_since: u32,
    last_battery: u32,
    size: i32,
    x: i32,
    y: i32,
    restore: Option<(u32, u32, u32)>,
    actions: [u32; 3],
    selection: Option<usize>,
    close: bool,
}
impl Dot {
    unsafe fn hide_menu(&mut self) {
        self.panel = null_mut();
        self.hide_band()
    }
    fn notify(&mut self, _: &[u8]) {}
    fn set_timeout(&mut self, _: u32) -> i32 {
        0
    }
}
static mut DOT: Option<Dot> = None;
static mut SHOW: bool = false;
static mut INVALIDATIONS: u32 = 0;
static mut HIDDEN: bool = false;
static mut IDLE: bool = false;
static mut BUSY: bool = false;
static mut SHOTS: u32 = 0;
static mut OPACITY: u32 = 0;
static mut CB: Option<unsafe extern "C" fn(Obj)> = None;
fn now() -> u32 {
    u32::MAX - 10
}
fn align(_: Obj, _: i32, _: i32) {}
fn delete(_: Obj) {}
mod components {
    use super::*;
    pub fn backend() {}
    pub struct Image {
        pub create: fn(Obj, *const c_void) -> Obj,
    }
    pub fn image_backend() -> Image {
        Image {
            create: |_, _| 8 as _,
        }
    }
}
mod ui {
    pub fn format_clock(_: &mut [u8; 6]) {}
}
mod brightness {
    pub fn get_auto() -> i32 {
        0
    }
    pub fn set_auto(_: i32) -> i32 {
        0
    }
    pub fn get() -> i32 {
        1
    }
    pub fn set(_: u32) -> i32 {
        0
    }
}
mod cube_runtime {
    pub fn valid_handler(_: u32, _: usize) -> bool {
        true
    }
    pub fn live_owner(_: u32) -> bool {
        true
    }
}
mod capture {
    use super::*;
    pub unsafe fn busy() -> bool {
        BUSY
    }
    pub fn success() -> bool {
        true
    }
    pub unsafe fn frame_ready() {
        SHOTS += 1;
    }
}
mod platform {
    use super::*;
    pub const LV_OBJ_FLAG_HIDDEN: u32 = 2;
    pub fn motion_event_object(p: Obj) -> Obj {
        p
    }
    pub fn lv_image_set_src(_: Obj, _: *const c_void) {}
    pub unsafe fn lvx_object_add_flag(_: Obj, f: u32) {
        if f == 2 {
            HIDDEN = true
        }
    }
    pub unsafe fn lv_obj_clear_flag(_: Obj, _: u32) {
        HIDDEN = false
    }
    pub fn lv_obj_set_style_bg_opa(_: Obj, _: u8, _: u32) {}
    pub fn lv_event_get_code(_: Obj) -> u32 {
        HIT_TEST
    }
    pub fn touch_point(_: Obj) -> Option<(i32, i32)> {
        None
    }
    pub mod p67_transitions {
        pub unsafe fn frame_fence() -> bool {
            super::IDLE
        }
    }
}
mod display {
    use super::*;
    pub fn power() -> u8 {
        2
    }
    pub fn layer() -> Obj {
        99 as _
    }
    pub unsafe fn frame_idle() -> bool {
        IDLE
    }
    pub fn battery_reading() -> Option<u32> {
        Some(20)
    }
    pub fn scale_corner(_: Obj, _: i32) {}
    pub mod home {
        pub fn rect(_: u32) -> (i32, i32, i32, i32) {
            (10, 10, 144, 60)
        }
        use super::*;
        pub unsafe fn listen(_: u32, f: unsafe extern "C" fn(Obj), _: u32) -> bool {
            CB = Some(f);
            true
        }
        pub unsafe fn unlisten(_: u32, _: unsafe extern "C" fn(Obj)) {
            CB = None
        }
        pub unsafe fn invalidate(p: u32) {
            assert_eq!(p, 99);
            INVALIDATIONS += 1;
        }
        pub fn drop_image(_: u32) {}
        pub fn clean<T>(p: *const T) {}
        pub unsafe fn set(_: u32, _: u32, n: u32) {
            OPACITY = n
        }
    }
}
unsafe extern "C" fn pixels(req: *const fan::Request, _: *mut u8) -> u32 {
    match req.cast::<u32>().read() {
        10 => SHOW as u32,
        4 if req.cast::<i32>().add(3).read() == 205 => 0,
        4 => 4,
        _ => 128,
    }
}
#[test]
fn overlay() {
    unsafe {
        IDLE = true;
        let mut d = Dot::default();
        d.fan.model = Some(pixels);
        d.panel = 1 as Obj;
        d.screen(1, 20);
        d.skin(220);
        assert!(OPACITY == 255);
        assert!(d.retract(300));
        assert!(d.retract(390));
        assert!(OPACITY > 0 && OPACITY < 255);
        assert!(!d.retract(480));

        for show in [false, true] {
            SHOW = show;
            BUSY = true;
            SHOTS = 0;
            INVALIDATIONS = 0;
            d.panel = 1 as Obj;
            d.toast = 2 as Obj;
            d.screen(1, 20);
            d.skin(220);
            d.start_shot(true).unwrap();
            assert!(d.panel.is_null() && d.toast.is_null() && d.fan.mode == 0 && HIDDEN != show);
            d.shot_tick(220, true);
            assert!(SHOTS == 0 && INVALIDATIONS == 1);
            CB.unwrap()(display::layer());
            CB.unwrap()(display::layer());
            IDLE = false;
            d.shot_tick(250, true);
            assert!(SHOTS == 0 && HIDDEN != show);
            IDLE = true;
            d.shot_tick(280, true);
            d.shot_tick(300, true);
            assert!(SHOTS == 0 && INVALIDATIONS == 2);
            CB.unwrap()(display::layer());
            IDLE = false;
            d.shot_tick(310, true);
            assert!(SHOTS == 0);
            IDLE = true;
            d.shot_tick(320, true);
            d.shot_tick(330, true);
            assert!(SHOTS == 1 && HIDDEN != show && matches!(CB, None));
            BUSY = false;
            d.shot_tick(370, true);
            assert!(!HIDDEN && d.fan.shot.is_none());
        }
    }
}

#[test]
fn first_outside_press_reaches_page_and_tray_cannot_retake_drag() {
    #[repr(C)]
    struct Hit {
        point: *const [i32; 2],
        result: u8,
    }
    unsafe fn test(target: Obj, x: i32, y: i32) -> bool {
        let point = [x, y];
        let mut hit = Hit {
            point: &point,
            result: 1,
        };
        let mut e = [
            target,
            target,
            HIT_TEST as Obj,
            null_mut(),
            ptr::from_mut(&mut hit).cast(),
        ];
        fan::hit_test(e.as_mut_ptr().cast());
        hit.result != 0
    }
    unsafe {
        let panel = 10 as Obj;
        let ball = 11 as Obj;
        let mut d = Dot::default();
        d.panel = panel;
        d.ring.root = ball;
        d.size = 48;
        d.x = 276;
        d.y = 12;
        d.fan.model = Some(pixels);
        d.screen(1, 20);
        DOT = Some(d);
        assert!(test(panel, 300, 36));
        assert!(test(panel, 205, 61));
        assert!(!test(panel, 276, 12));
        assert!(!test(ball, 276, 12));
        assert!((*ptr::addr_of!(DOT)).as_ref().unwrap().close);
        // A non-locked widget can be hit tested again as the finger moves.
        assert!(!test(panel, 205, 61));
        assert!(!test(ball, 300, 36));
        let mut d = (*ptr::addr_of_mut!(DOT)).take().unwrap();
        d.close = false;
        d.fan.sliding = true;
        DOT = Some(d);
        assert!(!test(panel, 50, 430));
        assert!(!(*ptr::addr_of_mut!(DOT)).take().unwrap().close);
    }
}
