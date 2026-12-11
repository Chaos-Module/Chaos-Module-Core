//! UI-thread motion ownership. Firmware calls occur after scheduler borrows end.
//! Every registration is removed before its containing object tree is deleted.

use crate::platform;
use chaos_ui::motion::{mix_color, Key, Mode, Owner, Preset, Tracks, ONE};
use core::{ffi::c_void, ptr};

const OBJECTS: usize = 256;
const TRACKS: usize = 48;
const COLOR: u8 = 0;

#[derive(Clone, Copy)]
struct Node {
    object: *mut c_void,
    parent: *mut c_void,
    serial: u32,
    background: u32,
    emphasis: i32,
    has_background: bool,
    bound: bool,
}

impl Node {
    const EMPTY: Self = Self {
        object: ptr::null_mut(), parent: ptr::null_mut(), serial: 0,
        background: 0, emphasis: 0, has_background: false, bound: false,
    };

    fn key(self) -> Key {
        Key { owner: Owner { page: self.parent as usize, generation: self.serial },
            object: self.object as usize, property: COLOR }
    }
}

static mut NODES: [Node; OBJECTS] = [Node::EMPTY; OBJECTS];
static mut ANIMATIONS: Tracks<TRACKS> = Tracks::new();
static mut TIMER: *mut c_void = ptr::null_mut();
static mut SERIAL: u32 = 0;
static mut LAST_MS: Option<u32> = None;
static mut MODE: Mode = Mode::Full;

unsafe fn find(object: *mut c_void) -> Option<usize> {
    if object.is_null() { return None; }
    (0..OBJECTS).find(|&index| NODES[index].object == object)
}

pub(crate) unsafe fn register(object: *mut c_void, parent: *mut c_void) {
    if object.is_null() || parent.is_null() || find(object).is_some() { return; }
    if let Some(index) = (0..OBJECTS).find(|&index| NODES[index].object.is_null()) {
        SERIAL = SERIAL.wrapping_add(1);
        NODES[index] = Node { object, parent, serial: SERIAL, ..Node::EMPTY };
    }
}

pub(crate) unsafe fn background(object: *mut c_void, color: u32) {
    if let Some(index) = find(object) {
        NODES[index].background = color;
        NODES[index].has_background = true;
    }
}

/// Subscribe separately from the existing click callback, preserving native
/// click/scroll arbitration and the callback's original event and ABI.
pub(crate) unsafe fn bind_press(object: *mut c_void) {
    let Some(index) = find(object) else { return; };
    if NODES[index].bound || !NODES[index].has_background { return; }
    NODES[index].bound = true;
    for code in [1, 3, 8] {
        platform::lv_obj_add_event_cb(object, feedback as *const () as *const c_void,
            code, ptr::null_mut());
    }
}

unsafe extern "C" fn feedback(event: *mut c_void) {
    if event.is_null() { return; }
    let object = platform::motion_event_object(event);
    let Some(index) = find(object) else { return; };
    let code = platform::lv_event_get_code(event);
    let pressed = match code { 1 => true, 3 | 8 => false, _ => return };
    let node = NODES[index];
    let target = if pressed { ONE } else { 0 };
    let preset = if pressed { Preset::Press } else { Preset::Release };
    let animations = &mut *ptr::addr_of_mut!(ANIMATIONS);
    if !animations.animate(node.key(), node.emphasis, target, preset, MODE) {
        apply(node.key(), target);
        return;
    }
    if MODE == Mode::Reduced {
        advance(4_000);
        return;
    }
    if TIMER.is_null() {
        LAST_MS = platform::motion_milliseconds();
        TIMER = platform::lv_timer_create(tick, 16, ptr::null_mut());
        if TIMER.is_null() { advance(4_000); }
    }
}

unsafe fn apply(key: Key, value: i32) {
    let object = key.object as *mut c_void;
    let Some(index) = find(object) else { return; };
    let node = NODES[index];
    if node.serial != key.owner.generation { return; }
    NODES[index].emphasis = value;
    // A local surface lift keeps text and touch geometry stable. Other motion
    // properties are added through the shared library and target adapter.
    let mut highlight = 0;
    for shift in [0, 8, 16] {
        highlight |= (((node.background >> shift) & 255) + 24).min(255) << shift;
    }
    platform::lv_obj_set_style_bg_color(object, mix_color(node.background, highlight, value), 0);
}

unsafe fn advance(elapsed: u32) {
    let mut frames = [None; TRACKS];
    (*ptr::addr_of_mut!(ANIMATIONS)).advance(elapsed, &mut frames);
    for frame in frames.into_iter().flatten() { apply(frame.key, frame.value); }
    stop_if_idle();
}

unsafe fn stop_if_idle() {
    if !(*ptr::addr_of!(ANIMATIONS)).pending() && !TIMER.is_null() {
        let timer = TIMER;
        TIMER = ptr::null_mut();
        platform::lv_timer_del(timer);
    }
}

unsafe extern "C" fn tick(timer: *mut c_void) {
    if timer.is_null() || timer != TIMER { return; }
    let now = platform::motion_milliseconds();
    let elapsed = match (now, LAST_MS) {
        (Some(now), Some(previous)) => now.wrapping_sub(previous),
        _ => 16,
    };
    LAST_MS = now;
    advance(elapsed);
}

/// Clear descendants in two passes so removing a parent never hides its children.
pub(crate) unsafe fn forget_tree(root: *mut c_void) {
    if root.is_null() { return; }
    let mut removed = [false; OBJECTS];
    for index in 0..OBJECTS {
        removed[index] = NODES[index].object == root || NODES[index].parent == root;
    }
    for _ in 0..OBJECTS {
        let mut changed = false;
        for index in 0..OBJECTS {
            if removed[index] || NODES[index].object.is_null() { continue; }
            let parent = NODES[index].parent;
            if (0..OBJECTS).any(|ancestor| removed[ancestor] && NODES[ancestor].object == parent) {
                removed[index] = true;
                changed = true;
            }
        }
        if !changed { break; }
    }
    for index in 0..OBJECTS {
        if removed[index] {
            (*ptr::addr_of_mut!(ANIMATIONS)).cancel_object(NODES[index].object as usize);
            NODES[index] = Node::EMPTY;
        }
    }
    stop_if_idle();
}

/// Finish visible feedback before suspension. The owner calls this on pause.
pub(crate) unsafe fn settle() {
    for index in 0..OBJECTS {
        let node = NODES[index];
        if !node.object.is_null() {
            (*ptr::addr_of_mut!(ANIMATIONS)).cancel_object(node.object as usize);
            if node.emphasis != 0 { apply(node.key(), 0); }
        }
    }
    stop_if_idle();
}

pub unsafe fn set_reduced_motion(reduced: bool) {
    MODE = if reduced { Mode::Reduced } else { Mode::Full };
    if reduced { settle(); }
}
