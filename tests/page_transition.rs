// SPDX-License-Identifier: Apache-2.0
//! Run the shared slide against a counting UI backend. No device timing claims.
#![allow(dead_code)]
use chaos_ui::{motion::ONE, PagePush, THEME};
use core::ffi::c_void;
use std::cell::RefCell;

#[path = "../core/src/page_transition.rs"]
mod page_transition;
#[cfg(chaos_application_service)]
mod io {
    pub unsafe fn chaos_fs_read(_: *const u8, _: *mut u8, _: u32) -> i32 { unreachable!() }
    pub unsafe fn fs_write_file(_: *const u8, _: &[u8]) -> bool { unreachable!() }
}
#[cfg(chaos_application_service)]
#[allow(unused_imports)]
#[path = "../core/src/metrics.rs"]
mod metrics;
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
    draw: Option<platform::LvTimerCb>,
    reject_draw: bool,
    reject_timer: bool,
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
    pub fn motion_event_object(event: *mut c_void) -> *mut c_void { event }
    pub unsafe fn subscribe(_: *mut c_void, cb: *const c_void, event: u32, _: *mut c_void) -> bool {
        assert_eq!(event, 25);
        if screen(|s| s.reject_draw) { return false; }
        screen(|s| s.draw = Some(core::mem::transmute::<*const c_void, LvTimerCb>(cb)));
        true
    }
    pub fn lv_timer_create(_: LvTimerCb, ms: u32, _: *mut c_void) -> *mut c_void {
        if screen(|s| s.reject_timer) { return core::ptr::null_mut(); }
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
    let _owner = OWNER.lock().unwrap();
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

// The device runs these callbacks on a single UI owner.
static OWNER: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(chaos_application_service)]
#[test]
fn rendered_poses_accept_early_turns_and_coalesce_repeated_wakeups() {
    let _owner = OWNER.lock().unwrap();
    unsafe {
        for forward in [true, false] {
            let mut slide = start(forward);
            let draw = screen(|s| { assert_eq!(s.timer, 8); s.draw.unwrap() });
            // 18 UI turns spanning 300 ms, including three that a 15 ms timer misses.
            let mut previous = 0;
            let mut old_turns = 0;
            for dt in [14, 19, 16, 18, 15, 18].into_iter().cycle().take(18) {
                let before = screen(|s| s.x[2]);
                draw(4 as _);
                draw(4 as _); // second tile, same pose
                let now = screen(|s| { s.now += dt; s.now });
                if now - previous >= 15 {
                    previous = now;
                    old_turns += 1;
                }
                assert!(!slide.advance());
                check_pose(&slide);
                assert_ne!(screen(|s| s.x[2]), before);
            }
            assert_eq!(screen(|s| s.now), 300);
            assert_eq!(old_turns, 15);
            let before = slide.spring();
            let writes = screen(|s| { s.now += 8; s.writes });
            draw(6 as _); // unrelated object
            assert!(!slide.advance());
            assert_eq!(screen(|s| s.writes), writes);
            assert_eq!(slide.spring().value(), before.value());
            screen(|s| s.now += 8);
            assert!(!slide.advance()); // clipped shade: deadline still advances time
            assert_ne!(slide.spring().value(), before.value());
            slide.finish();
            draw(4 as _);
        }
    }
}

#[cfg(chaos_application_service)]
#[test]
fn drag_reversal_is_immediate_and_a_clock_jump_cannot_stall_the_slide() {
    let _owner = OWNER.lock().unwrap();
    unsafe {
        let mut slide = start(true);
        slide.follow_drag(ONE / 4);
        check_pose(&slide);
        slide.follow_drag(ONE / 2);
        check_pose(&slide);
        slide.release_drag(true, -ONE);
        let draw = screen(|s| s.draw.unwrap());
        draw(4 as _);
        screen(|s| s.now = 12);
        assert!(!slide.advance());
        assert!(slide.spring().value() < ONE / 2);
        let at = slide.spring().value();
        slide.redirect_quickly(true);
        assert_eq!(slide.spring().value(), at);
        draw(4 as _);
        screen(|s| s.now += 12);
        assert!(!slide.advance());
        assert!(slide.spring().value() > at);
        check_pose(&slide);
        screen(|s| s.now += 4_000);
        assert!(slide.advance());
        slide.finish();
    }
}

#[cfg(chaos_application_service)]
#[test]
fn failed_setup_releases_the_slot_and_missing_draws_keep_the_old_deadline() {
    let _owner = OWNER.lock().unwrap();
    unsafe {
        let layers = Layers { background: 1 as _, foreground: 2 as _, clip: 3 as _ };
        screen(|s| *s = Display { reject_timer: true, ..Display::default() });
        for _ in 0..5 {
            assert!(PageTransition::with_layers(layers, true, None, None, tick).is_none());
            assert_eq!(screen(|s| s.deleted), 4);
        }
        let slide = start(true);
        assert_eq!(screen(|s| s.timer), 8);
        slide.finish();
        screen(|s| *s = Display { reject_draw: true, ..Display::default() });
        let mut slide = PageTransition::with_layers(layers, true, None, None, tick).unwrap();
        assert_eq!(screen(|s| s.timer), 15);
        screen(|s| s.now = 15);
        assert!(!slide.advance());
        assert!(slide.spring().value() > 0);
        slide.finish();
    }
}

#[cfg(chaos_application_service)]
#[test]
fn draw_history_counts_distinct_poses_and_excludes_holds_and_clock_changes() {
    use page_transition::intervals;
    let _owner = OWNER.lock().unwrap();
    intervals::reset();
    let mut text = [0u8; 80];
    assert!(intervals::readout(&mut text).is_none());
    unsafe {
        let mut slide = start(true);
        let draw = screen(|s| s.draw.unwrap());
        for ms in [0, 16, 33, 66] {
            screen(|s| s.now = ms);
            draw(4 as _);
            screen(|s| s.now += 2);
            draw(4 as _);
            screen(|s| s.now += 6);
            assert!(!slide.advance());
        }
        slide.follow_drag(ONE / 2);
        draw(4 as _);
        screen(|s| s.now += 500);
        slide.release_drag(false, 0);
        for ms in [590, 606] {
            screen(|s| s.now = ms);
            draw(4 as _);
            screen(|s| s.now += 8);
            assert!(!slide.advance());
        }
        slide.finish();
    }
    assert_eq!(intervals::readout(&mut text).unwrap(),
        "平均 20.5 ms\n最长 33 ms\n>20 ms  1/4\0".as_bytes());
    for _ in 0..120 { intervals::record(17); }
    for dt in [0, 1_000, u32::MAX] { intervals::record(dt); }
    assert_eq!(intervals::readout(&mut text).unwrap(),
        "平均 17.0 ms\n最长 17 ms\n>20 ms  0/120\0".as_bytes());
}
