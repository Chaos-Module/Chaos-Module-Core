// SPDX-License-Identifier: Apache-2.0
//! Exercise the production navigation queue and shared card renderer on the host.
use core::{ffi::c_void, ptr};
use std::sync::Mutex;

#[path = "../core/src/cube_pages/status_rows.rs"]
mod status_rows;
mod ui { pub const SCREEN_H: i32 = 480; }
const ROWS: usize = 32;
#[derive(Clone, Copy, PartialEq)]
struct Route {
    owner: Option<u32>, page: u32, depth: usize, input: bool,
}
struct Presented { route: Route, content: *mut c_void }
struct Render { owner: u32, list: Option<u32>, y: i32, count: usize }
const ROOT: Route = Route { owner: Some(42), page: 0, depth: 0, input: false };
static mut PRESENTED: Option<Presented> = None;
static mut VISIBLE: bool = true;
static mut DIRTY: bool = false;
static mut DEPTH: usize = 0;
static mut STACK: [u32; 1] = [0];
static mut SELECTED: Option<usize> = Some(0);
static mut ACTIONS: [Option<u16>; ROWS] = [None; ROWS];
static mut MOVING: bool = true;
static mut CREATED: usize = 0;
static mut POSITION: i32 = 0;
static mut ACTIVE: u32 = 42;
static mut NO_TIMER: bool = false;
static mut STEP: Option<unsafe extern "C" fn(*mut c_void)> = None;
static LABELS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static BINDS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
unsafe extern "C" fn unexpected(_: *mut c_void) {}
unsafe extern "C" fn expected(_: *mut c_void) { unsafe { ACTIVE = 20; } }
const CLICK: [unsafe extern "C" fn(*mut c_void); ROWS] = {
    let mut entries = [unexpected as unsafe extern "C" fn(*mut c_void); ROWS];
    entries[5] = expected;
    entries
};
unsafe fn bookmark_y(_: Route, _: u32) -> Option<i32> { Some(POSITION) }
fn active_pages(_: usize) -> Option<((), u32)> { Some(((), unsafe { ACTIVE })) }
unsafe fn transitioning() -> bool { MOVING }
use page_transition::PageLayer;
pub(crate) fn pending() -> bool { false }
static DELETED: Mutex<Vec<usize>> = Mutex::new(Vec::new());
mod cube_pages { pub(super) use super::{ROWS, transitioning}; }
mod page_transition {
    pub struct PageLayer(pub usize);
    impl PageLayer {
        pub unsafe fn delete(self) { super::DELETED.lock().unwrap().push(self.0); }
    }
}
#[path = "../core/src/navigation/retire.rs"]
pub(crate) mod retire;
mod navigation {
    pub(crate) use super::{pending, retire};
}
mod platform {
    pub unsafe fn lvx_object_delete(obj: *mut core::ffi::c_void) {
        super::DELETED.lock().unwrap().push(obj as usize);
    }
    use super::*;
    pub unsafe fn list_scroll_y(_: *mut c_void) -> i32 { POSITION }
    pub unsafe fn lv_timer_create(cb: unsafe extern "C" fn(*mut c_void), _: u32, _: *mut c_void) -> *mut c_void {
        if NO_TIMER { return ptr::null_mut(); }
        STEP = Some(cb);
        1 as _
    }
    pub unsafe fn lv_timer_del(_: *mut c_void) { STEP = None; }
}
mod components {
    use super::*;
    unsafe extern "C" fn create(p: *mut c_void) -> *mut c_void { CREATED += 1; p }
    unsafe extern "C" fn text(_: *mut c_void, s: *const u8) {
        LABELS.lock().unwrap().push(std::ffi::CStr::from_ptr(s.cast()).to_string_lossy().into_owned());
    }
    unsafe extern "C" fn pair(_: *mut c_void, _: i32, _: i32) {}
    unsafe extern "C" fn align(_: *mut c_void, _: u32, _: i32, _: i32) {}
    unsafe extern "C" fn flag(_: *mut c_void, _: u32) {}
    unsafe extern "C" fn flat(_: *mut c_void) {}
    unsafe extern "C" fn int(_: *mut c_void, _: i32) {}
    unsafe extern "C" fn bind(_: *mut c_void, cb: unsafe extern "C" fn(*mut c_void)) {
        BINDS.lock().unwrap().push(cb as usize);
    }
    pub fn backend() -> chaos_ui::Backend {
        chaos_ui::Backend {
            label_create: create, object_create: create, label_set_text: text,
            object_set_size: pair, object_align: align, object_add_flag: flag, object_clear_flag: flag,
            object_flatten: flat, object_set_bg: flag, object_set_radius: int, label_set_color: flag,
            label_set_font_size: int, object_on_click: bind,
        }
    }
}
// Run on the same UI owner as the gesture cases below. Count native object
// and label creation, not elapsed time on the host.
unsafe fn entry_cost(parent: *mut c_void, navigating: bool) -> (usize, usize, i32) {
    CREATED = 0;
    MOVING = true;
    status_rows::begin(ROOT, navigating);
    let mut frame = Render {
        owner: 42,
        list: Some(1),
        y: chaos_ui::THEME.header_h + 6 + 13 + 3 * (106 + 8) + 50,
        count: 4,
    };
    for _ in 0..7 {
        let labels: [&[u8]; 4] = [b"Clock\0", b"app.clock\0", b"shown\0", b"ready\0"];
        let h = status_rows::defer(&frame, 1, labels).unwrap_or_else(|| {
            let card = chaos_ui::StatusCard {
                info: chaos_ui::InfoCardSpec { y: frame.y, title: labels[0], value: labels[1] },
                captions: [labels[2], labels[3]], active: [true, false], selected: false,
                open: Some(expected), actions: [Some(expected), Some(expected)],
            };
            chaos_ui::status_card(&components::backend(), parent, card).unwrap().1
        });
        frame.y += h + 8;
        frame.count += 3;
    }
    status_rows::resume();
    let first = CREATED;
    MOVING = false;
    for _ in 0..7 {
        if let Some(cb) = STEP { cb(1 as _); }
    }
    assert!(matches!(STEP, None));
    (first, CREATED, frame.y)
}

#[test]
fn entry_and_back_prioritize_the_viewport_and_preserve_actions_and_owner() {
    unsafe {
        let parent = 10 as *mut c_void;
        PRESENTED = Some(Presented { route: ROOT, content: parent });
        let eager = entry_cost(parent, false);
        let staged = entry_cost(parent, true);
        assert_eq!(eager.0, 49);
        assert_eq!(staged.0, 14);
        assert_eq!((staged.1, staged.2), (eager.1, eager.2));
        LABELS.lock().unwrap().clear();
        BINDS.lock().unwrap().clear();
        MOVING = true;
        let child = Presented { route: Route { page: 1, depth: 1, ..ROOT }, content: 11 as _ };
        let mut frame = Render { owner: 42, list: Some(1), y: 1300, count: 5 };
        let mut label = *b"Clock\0";
        let queue = |frame: &Render, label: &[u8]| status_rows::defer(
            frame, 1, [label,b"app.clock\0",b"yes\0",b"no\0"]);
        // A seven-card application page has three controls and a heading
        // before the first card. Both shortcuts and More should build only
        // the first screen plus prefetch before the first navigation frame.
        let more = Presented { route: Route { owner: None, ..ROOT }, content: 12 as _ };
        for (previous, direct) in [(None, true), (Some(&more), false)] {
            let entering = status_rows::navigating(ROOT, previous, direct, false);
            assert!(entering);
            status_rows::begin(ROOT, entering);
            let mut eager = Vec::new();
            for index in 0..7 {
                frame.y = chaos_ui::THEME.header_h + 6 + 13 + 3 * (106 + 8) + 50 + 195 * index;
                frame.count = 5 + 3 * index as usize;
                if queue(&frame, &label).is_none() { eager.push(index); }
            }
            assert_eq!(eager, [0, 1]);
            status_rows::resume();
            let tick = STEP.unwrap();
            tick(1 as _);
            assert!(LABELS.lock().unwrap().is_empty());
            // A back gesture before settle must discard all pending cards.
            status_rows::clear();
            tick(1 as _);
            assert!(LABELS.lock().unwrap().is_empty());
            assert!(matches!(STEP, None));
        }
        assert!(!status_rows::navigating(ROOT, None, false, false));
        assert!(!status_rows::navigating(ROOT, Some(&more), false, true));
        assert!(!status_rows::navigating(ROOT, (&*ptr::addr_of!(PRESENTED)).as_ref(), true, false));
        assert!(!status_rows::navigating(Route { input: true, ..ROOT }, None, true, false));
        assert!(!status_rows::navigating(Route { owner: Some(99), ..ROOT }, Some(&child), false, false));
        assert!(status_rows::navigating(child.route, (&*ptr::addr_of!(PRESENTED)).as_ref(), false, false));
        frame.count = 5;
        frame.y = 1300;
        status_rows::begin(ROOT, false);
        assert!(queue(&frame, &label).is_none());
        status_rows::begin(ROOT, status_rows::navigating(ROOT, Some(&child), false, false));
        POSITION = 1200;
        assert!(queue(&frame, &label).is_none());
        ACTIONS[5] = Some(100);
        POSITION = 0;
        assert_eq!(queue(&frame, &label), Some(187));
        label[0] = b'X';
        frame.y = 1900;
        assert_eq!(queue(&frame, &label), Some(187));
        status_rows::resume();
        let tick = STEP.unwrap();
        tick(1 as _);
        assert!(LABELS.lock().unwrap().is_empty());
        status_rows::scrolled(parent, 850);
        tick(1 as _);
        assert_eq!(LABELS.lock().unwrap()[0], "Clock");
        assert_eq!(*BINDS.lock().unwrap(), [expected as *const () as usize]);
        status_rows::pause();
        tick(1 as _);
        assert_eq!(BINDS.lock().unwrap().len(), 1);
        status_rows::resume();
        ACTIVE = 99;
        tick(1 as _);
        assert!(matches!(STEP, None));
        assert_eq!(BINDS.lock().unwrap().len(), 1);
        ACTIVE = 42;
        MOVING = false;
        status_rows::begin(ROOT, status_rows::navigating(ROOT, Some(&child), false, false));
        for _ in 0..2 { assert!(queue(&frame, &label).is_some()); }
        status_rows::resume();
        tick(1 as _);
        assert_eq!(BINDS.lock().unwrap().len(), 2);
        tick(1 as _);
        assert_eq!(BINDS.lock().unwrap().len(), 3);
        assert!(matches!(STEP, None));
        NO_TIMER = true;
        status_rows::begin(ROOT, status_rows::navigating(ROOT, Some(&child), false, false));
        assert!(queue(&frame, &label).is_some());
        status_rows::resume();
        assert_eq!(BINDS.lock().unwrap().len(), 4);
        assert!(matches!(STEP, None));

        // Offscreen lists must never accumulate or survive a launcher pause.
        status_rows::forget_mounted();
        for id in 31..=33 { status_rows::mounted(parent, id as _); }
        assert!(!status_rows::retire(parent, PageLayer(30))); // no timer
        NO_TIMER = false;
        assert!(!status_rows::retire(11 as _, PageLayer(30)));
        assert!(status_rows::retire(parent, PageLayer(30)));
        assert!(!status_rows::retire(parent, PageLayer(40)));
        status_rows::forget_mounted();
        let release = STEP.unwrap();
        MOVING = true;
        release(1 as _);
        MOVING = false;
        release(2 as _);
        assert!(DELETED.lock().unwrap().is_empty());
        for count in 1..=4 {
            release(1 as _);
            assert_eq!(DELETED.lock().unwrap().len(), count);
        }
        assert_eq!(*DELETED.lock().unwrap(), [33,32,31,30]);
        assert!(matches!(STEP, None));
        status_rows::mounted(parent, 41 as _);
        status_rows::mounted(parent, 42 as _);
        assert!(status_rows::retire(parent, PageLayer(40)));
        release(1 as _);
        retire::drain();
        release(1 as _);
        assert_eq!(*DELETED.lock().unwrap(), [33,32,31,30,42,40]);
        assert!(matches!(STEP, None));
    }
}
