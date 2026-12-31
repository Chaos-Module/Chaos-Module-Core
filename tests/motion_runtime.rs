//! Exercise the production UI motion owner with modeled firmware events/time.
#![allow(dead_code)]
use std::{ffi::c_void, sync::Mutex};

#[path = "../core/src/motion.rs"] mod motion;

#[derive(Clone, Copy)]
struct Event { object: usize, code: u32 }

struct State {
    now: Option<u32>,
    callback: Option<unsafe extern "C" fn(*mut c_void)>,
    event: Option<unsafe extern "C" fn(*mut c_void)>,
    timer: usize,
    stopped: usize,
    colors: Vec<(usize, u32)>,
    filters: Vec<u32>,
}
static STATE: Mutex<State> = Mutex::new(State {
    now: Some(0), callback: None, event: None, timer: 0, stopped: 0,
    colors: Vec::new(), filters: Vec::new(),
});

#[cfg(feature = "cube-intake")]
mod navigation {
    pub static mut SWIPES: usize = 0;
    pub unsafe fn defer_swipe() { SWIPES += 1; }
    pub unsafe fn pointer_event(_: *mut super::c_void) -> bool { false }
}
#[cfg(feature = "cube-intake")]
mod scroll_indicator { pub fn forget_object(_: *mut super::c_void) {} }

mod platform {
    pub static mut X: i32 = 0;
    pub unsafe fn touch_point(_: *mut super::c_void) -> Option<(i32,i32)> { Some((X, 350)) }
    use super::*;
    pub unsafe fn motion_event_object(event: *mut c_void) -> *mut c_void {
        (*(event.cast::<Event>())).object as *mut c_void
    }
    pub unsafe fn lv_event_get_code(event: *mut c_void) -> u32 { (*(event.cast::<Event>())).code }
    pub unsafe fn motion_milliseconds() -> Option<u32> { STATE.lock().unwrap().now }
    pub unsafe fn lv_obj_add_event_cb(_: *mut c_void, cb: *const c_void, code: u32, _: *mut c_void) {
        let mut state = STATE.lock().unwrap();
        state.filters.push(code);
        state.event = Some(std::mem::transmute(cb));
    }
    pub unsafe fn lv_obj_set_style_bg_color(object: *mut c_void, color: u32, selector: u32) {
        assert_eq!(selector, 0);
        STATE.lock().unwrap().colors.push((object as usize, color));
    }
    pub unsafe fn lv_obj_set_style_bg_opa(_: *mut c_void, _: u8, _: u32) {}
    pub unsafe fn lv_timer_create(cb: unsafe extern "C" fn(*mut c_void), period: u32, _: *mut c_void) -> *mut c_void {
        assert_eq!(period, 16);
        let mut state = STATE.lock().unwrap();
        state.timer += 1;
        state.callback = Some(cb);
        state.timer as *mut c_void
    }
    pub unsafe fn lv_timer_del(_: *mut c_void) {
        let mut state = STATE.lock().unwrap();
        state.stopped += 1;
        state.callback = None;
    }
}

fn event(object: usize, code: u32) {
    let callback = STATE.lock().unwrap().event.unwrap();
    let mut event = Event { object, code };
    unsafe { callback((&mut event as *mut Event).cast()); }
}

fn advance(milliseconds: u32) {
    let (callback, timer) = {
        let mut state = STATE.lock().unwrap();
        state.now = state.now.map(|now| now.wrapping_add(milliseconds));
        (state.callback, state.timer)
    };
    if let Some(callback) = callback { unsafe { callback(timer as *mut c_void); } }
}

#[test]
fn feedback_reverses_cancels_and_cleans_up_through_the_production_owner() {
    unsafe {
        motion::register(10 as _, 1 as _);
        motion::register(11 as _, 10 as _);
        motion::background(11 as _, 0x262626);
        motion::bind_press(11 as _);
        motion::bind_press(11 as _);
    }
    assert_eq!(STATE.lock().unwrap().filters, [1, 2, 3, 8]);
    event(11, 1);
    advance(40);
    let pressed = STATE.lock().unwrap().colors.last().unwrap().1;
    assert!(pressed > 0x262626 && pressed < 0x3e3e3e);
    event(11, 2);
    assert_eq!(STATE.lock().unwrap().colors.last(), Some(&(11, pressed)));
    event(11, 8);
    advance(16);
    for _ in 0..80 { advance(16); }
    assert_eq!(STATE.lock().unwrap().colors.last(), Some(&(11, 0x262626)));
    assert!(STATE.lock().unwrap().callback.is_none());

    event(11, 1);
    advance(16);
    let (stale, timer) = {
        let state = STATE.lock().unwrap();
        (state.callback.unwrap(), state.timer)
    };
    unsafe { motion::forget_tree(1 as _); }
    let count = STATE.lock().unwrap().colors.len();
    unsafe { stale(timer as *mut c_void); }
    event(11, 8);
    assert_eq!(STATE.lock().unwrap().colors.len(), count);
    assert!(STATE.lock().unwrap().callback.is_none());

    unsafe {
        motion::register(11 as _, 1 as _);
        motion::background(11 as _, 0x2478f5);
        motion::bind_press(11 as _);
        motion::set_reduced_motion(true);
    }
    event(11, 1);
    assert_eq!(STATE.lock().unwrap().colors.last(), Some(&(11, 0x3c90ff)));
    event(11, 3);
    assert_eq!(STATE.lock().unwrap().colors.last(), Some(&(11, 0x2478f5)));
    assert!(STATE.lock().unwrap().callback.is_none());

    unsafe { motion::set_reduced_motion(false); }
    STATE.lock().unwrap().now = None;
    event(11, 1);
    advance(16);
    assert!(STATE.lock().unwrap().colors.last().unwrap().1 > 0x2478f5);
    unsafe { motion::settle(); }
    assert_eq!(STATE.lock().unwrap().colors.last(), Some(&(11, 0x2478f5)));
    assert!(STATE.lock().unwrap().callback.is_none());
    unsafe {
        motion::forget_tree(1 as _);
        // Allocate the leaf in a slot before its ancestors, with another
        // live tree alongside it. The root is owned by the firmware.
        motion::register(20 as _, 2 as _);
        motion::register(31 as _, 3 as _);
        motion::register(32 as _, 31 as _);
        motion::register(41 as _, 4 as _);
        motion::forget_tree(2 as _);
        motion::register(33 as _, 32 as _);
        motion::background(33 as _, 0x2478f5);
        motion::bind_press(33 as _);
    }
    event(33, 1);
    assert!(STATE.lock().unwrap().callback.is_some());
    unsafe { motion::forget_tree(4 as _); }
    assert!(STATE.lock().unwrap().callback.is_some());
    unsafe { motion::forget_tree(3 as _); }
    assert!(STATE.lock().unwrap().callback.is_none());

    // Fill the registry repeatedly. Reuse the first hole while the tail is
    // live, then return every slot, including the high-water mark.
    unsafe {
        for cycle in 0..3usize {
            let base = 1000 + cycle * 300;
            for i in 0..256usize {
                motion::register((base + i) as _, (10 + i.min(1)) as _);
            }
            let before = STATE.lock().unwrap().filters.len();
            let bind = |id: usize| {
                motion::background(id as _, 0x2478f5);
                motion::bind_press(id as _);
            };
            bind(base + 255);
            motion::register((base + 256) as _, 12 as _);
            bind(base + 256);
            assert_eq!(STATE.lock().unwrap().filters.len(), before + 4);
            motion::forget_tree(10 as _);
            motion::register((base + 256) as _, 12 as _);
            bind(base + 256);
            assert_eq!(STATE.lock().unwrap().filters.len(), before + 8);
            motion::forget_tree(11 as _);
            motion::forget_tree(12 as _);
        }
    }

    // Run serially with the existing global motion owner.
    #[cfg(feature = "cube-intake")]
    unsafe {
        for (object, is_key) in [(501usize, true), (502, false)] {
            motion::register(object as _, 500 as _);
            motion::background(object as _, 0x262626);
            motion::bind_press(object as _);
            if is_key { motion::bind_key_press(object as _, 503 as _); }
            for dx in [85, -85, 2] {
                platform::X = 120;
                event(object, 1);
                platform::X += dx;
                event(object, 8);
                let mut click = Event { object, code: 7 };
                assert_eq!(motion::accepts_tap(core::ptr::addr_of_mut!(click).cast()), dx == 2);
                assert_eq!({ navigation::SWIPES }, usize::from(!is_key), "key={is_key}, dx={dx}");
            }
        }
        motion::forget_tree(500 as _);
    }
}
