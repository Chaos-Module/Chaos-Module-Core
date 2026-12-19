// SPDX-License-Identifier: Apache-2.0
//! Run the shared slide against a counting UI backend. No device timing claims.
#![allow(dead_code)]
use chaos_ui::{motion::ONE, PagePush, THEME};
use core::ffi::c_void;
use std::cell::RefCell;

#[path = "../core/src/page_transition.rs"]
mod page_transition;
use page_transition::{Layers, PageTransition};

#[derive(Default)]
struct Display {
    now: u32,
    x: [i32; 4],
    shade: u8,
    writes: usize,
    aligns: usize,
    timer: u32,
    deleted: usize,
}

thread_local!(static SCREEN: RefCell<Display> = RefCell::default());
fn screen<T>(f: impl FnOnce(&mut Display) -> T) -> T {
    SCREEN.with(|s| f(&mut s.borrow_mut()))
}
mod navigation {
    pub fn pending() -> bool { false }
    pub fn dragging() -> bool { false }
}
mod cube_management { pub fn sliding() -> bool { false } }
mod cube_pages { pub fn transitioning() -> bool { false } }
mod motion { pub fn reduced_motion() -> bool { false } }
mod core_pages {
    use super::*;
    pub fn scrolling_body(p: *mut c_void) -> *mut c_void { p }
}
mod scroll_indicator {
    use super::*;
    pub fn on_canvas(_: *mut c_void, _: *mut c_void) {}
}
mod platform {
    use super::*;
    pub type LvTimerCb = unsafe extern "C" fn(*mut c_void);
    pub unsafe fn motion_milliseconds() -> Option<u32> { Some(screen(|s| s.now)) }
    pub fn lv_timer_create(_: LvTimerCb, ms: u32, _: *mut c_void) -> *mut c_void {
        screen(|s| s.timer = ms);
        5 as _
    }
    pub fn lv_timer_del(timer: *mut c_void) {
        assert_eq!(timer as usize, 5);
        screen(|s| s.timer = 0);
    }
    pub fn lvx_object_delete(obj: *mut c_void) { screen(|s| s.deleted = obj as usize); }
    pub fn lv_obj_set_style_bg_opa(obj: *mut c_void, value: u8, _: u32) {
        assert_eq!(obj as usize, 4);
        screen(|s| { s.shade = value; s.writes += 1; });
    }
    pub mod p67_display {
        use super::*;
        pub fn page_x(obj: *mut c_void, x: i32) {
            screen(|s| { s.x[obj as usize] = x; s.writes += 1; });
        }
    }
}
mod components {
    use super::*;
    unsafe extern "C" fn create(_: *mut c_void) -> *mut c_void { 4 as _ }
    unsafe extern "C" fn align(obj: *mut c_void, _: u32, x: i32, _: i32) {
        if obj as usize != 4 {
            screen(|s| s.aligns += 1);
            platform::p67_display::page_x(obj, x);
        }
    }
    unsafe extern "C" fn text(_: *mut c_void, _: *const u8) {}
    unsafe extern "C" fn pair(_: *mut c_void, _: i32, _: i32) {}
    unsafe extern "C" fn flag(_: *mut c_void, _: u32) {}
    unsafe extern "C" fn flat(_: *mut c_void) {}
    unsafe extern "C" fn int(_: *mut c_void, _: i32) {}
    unsafe extern "C" fn bind(_: *mut c_void, _: platform::LvTimerCb) {}
    pub fn backend() -> chaos_ui::Backend {
        chaos_ui::Backend {
            label_create: create, object_create: create, label_set_text: text,
            object_set_size: pair, object_align: align, object_add_flag: flag,
            object_clear_flag: flag, object_flatten: flat, object_set_bg: flag,
            object_set_radius: int, label_set_color: flag, label_set_font_size: int,
            object_on_click: bind,
        }
    }
}

unsafe extern "C" fn tick(_: *mut c_void) {}
unsafe fn start(forward: bool) -> PageTransition {
    screen(|s| *s = Display::default());
    let layers = Layers { background: 1 as _, foreground: 2 as _, clip: 3 as _ };
    PageTransition::with_layers(layers, forward, None, None, tick).unwrap()
}
fn check_pose(slide: &PageTransition) {
    let expected = PagePush::at(slide.spring().value());
    screen(|s| {
        assert_eq!(s.x[1] + s.x[3], expected.background_x);
        assert_eq!(s.x[3] + THEME.screen_w, expected.foreground_x);
        assert_eq!(s.x[2], expected.foreground_x);
        assert_eq!(s.shade, expected.shade);
        assert!(s.x[1] + s.x[3] <= 0);
    });
}

#[test]
fn exact_parallax_and_dimming_with_minimal_writes() {
    unsafe {
        for forward in [false, true] {
            let mut slide = start(forward);
            check_pose(&slide);
            assert_eq!(screen(|s| s.writes), if forward { 2 } else { 3 });
            for i in 0..=THEME.screen_w {
                let at = i * ONE / THEME.screen_w;
                let position = if forward { at } else { ONE - at };
                let before = screen(|s| (s.x, s.shade, s.writes));
                slide.follow_drag(position);
                check_pose(&slide);
                slide.follow_drag(position);
                screen(|s| {
                    let changes = s.x.iter().zip(before.0).filter(|(a,b)| **a != *b).count();
                    assert_eq!(s.writes - before.2, changes + usize::from(s.shade != before.1));
                });
            }
            slide.finish();
            screen(|s| {
                assert_eq!(s.x, [0; 4]);
                assert_eq!(s.timer, 0);
                assert_eq!(s.deleted, 4);
                assert_eq!(s.aligns == 0, cfg!(chaos_application_service));
            });
        }
    }
}
