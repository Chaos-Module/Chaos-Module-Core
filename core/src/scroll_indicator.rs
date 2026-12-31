//! List-owned overlays. Native Scroll includes drag, inertia and elastic
//! movement. Native Delete invalidates the handles before their children free.

use crate::{components, motion, platform};
use chaos_ui::{ScrollIndicator, THEME};
use core::{ffi::c_void, ptr};

const MAX_LISTS: usize = 12;
const FRAME_MS: u32 = 16;
const HOLD_MS: u32 = 480;
const FADE_MS: u32 = 160;

#[derive(Clone, Copy)]
struct List {
    object: *mut c_void,
    parent: *mut c_void,
    viewport: i32,
    visual: Option<ScrollIndicator>,
    attempted: bool,
}

impl List {
    const EMPTY: Self = Self {
        object: ptr::null_mut(), parent: ptr::null_mut(), viewport: THEME.screen_h - THEME.header_h,
        visual: None, attempted: false,
    };
}

static mut LISTS: [List; MAX_LISTS] = [List::EMPTY; MAX_LISTS];
static mut ACTIVE: Option<usize> = None;
static mut TIMER: *mut c_void = ptr::null_mut();
static mut LAST: Option<u32> = None;
static mut AGE: u32 = 0;

pub(crate) unsafe fn attach(object: *mut c_void) {
    let Some(index) = (0..MAX_LISTS).find(|&index| LISTS[index].object.is_null()) else { return; };
    LISTS[index] = List { object, parent: object, ..List::EMPTY };
    for code in [platform::LIST_INDICATOR_EVENTS.0, platform::LIST_INDICATOR_EVENTS.1] {
        platform::lv_obj_add_event_cb(object, event as *const () as *const c_void, code, ptr::null_mut());
    }
}

/// A dedicated full-screen canvas owns exactly one list and is retired
/// with it. Late additions to the list cannot paint above its sibling.
pub(crate) unsafe fn on_canvas(object: *mut c_void, canvas: *mut c_void) {
    if let Some(index) = find(object) {
        if !LISTS[index].attempted { LISTS[index].parent = canvas; }
    }
}

pub(crate) unsafe fn resize(object: *mut c_void, viewport: i32) {
    if let Some(index) = find(object) { LISTS[index].viewport = viewport; }
}

unsafe fn find(object: *mut c_void) -> Option<usize> {
    if object.is_null() { return None; }
    (0..MAX_LISTS).find(|&index| LISTS[index].object == object)
}

pub(crate) unsafe fn observes(object: *mut c_void) -> bool {
    find(object).is_some()
}

/// Follow native drag, fling and recoil. Do not count the visual hold/fade
/// as interaction; the existing timer ages this without another clock read.
pub(crate) unsafe fn moving() -> bool {
    matches!(ACTIVE, Some(_)) && AGE < 96
}

unsafe fn detach(index: usize) {
    LISTS[index] = List::EMPTY;
    if ACTIVE == Some(index) { stop(); }
}

/// Release the overlay before a Core-owned ancestor is removed. The native
/// Delete callback remains the fallback for firmware-owned destruction.
pub(crate) unsafe fn forget_object(object: *mut c_void) {
    if let Some(index) = find(object) { detach(index); }
}

unsafe extern "C" fn event(event: *mut c_void) {
    let object = platform::motion_event_object(event);
    let Some(index) = find(object) else { return; };
    if platform::lv_event_get_code(event) == platform::LIST_INDICATOR_EVENTS.1 {
        detach(index);
        return;
    }

    let position = platform::list_scroll_y(object);
    let remaining = platform::list_scroll_bottom(object);
    let (position, remaining) = crate::cube_pages::scrolling::indicator(object, position, remaining);
    let backend = components::backend();
    let viewport = LISTS[index].viewport;
    if position.saturating_add(remaining) <= 0 {
        if ACTIVE == Some(index) { hide(); }
        return;
    }

    if !LISTS[index].attempted {
        LISTS[index].attempted = true;
        LISTS[index].visual = ScrollIndicator::create(&backend, LISTS[index].parent, platform::LV_OBJ_FLAG_FLOATING);
    }
    // Do not borrow LISTS across native layout calls (they can emit events).
    let Some(mut visual) = LISTS[index].visual else { return; };
    if !visual.update(&backend, viewport, position, remaining) || LISTS[index].object != object {
        return;
    }
    LISTS[index].visual = Some(visual);
    if ACTIVE != Some(index) { hide(); }
    if TIMER.is_null() { TIMER = platform::lv_timer_create(tick, FRAME_MS, ptr::null_mut()); }
    if TIMER.is_null() { return; }
    if ACTIVE != Some(index) || AGE > HOLD_MS { visual.show(&backend, 255, opacity); }
    ACTIVE = Some(index);
    AGE = 0;
    LAST = platform::motion_milliseconds();
}

unsafe fn opacity(object: *mut c_void, amount: u8) {
    platform::lv_obj_set_style_bg_opa(object, amount, 0);
}

unsafe fn stop() {
    ACTIVE = None;
    let timer = TIMER;
    TIMER = ptr::null_mut();
    if !timer.is_null() { platform::lv_timer_del(timer); }
}

pub(crate) unsafe fn hide() {
    if let Some(visual) = ACTIVE.and_then(|index| LISTS[index].visual) {
        visual.show(&components::backend(), 0, opacity);
    }
    stop();
}

unsafe extern "C" fn tick(timer: *mut c_void) {
    if timer.is_null() || timer != TIMER { return; }
    let now = platform::motion_milliseconds();
    let elapsed = now.zip(LAST).map_or(FRAME_MS, |(now, last)| now.wrapping_sub(last));
    LAST = now;
    AGE = AGE.saturating_add(elapsed);
    if AGE <= HOLD_MS { return; }
    if AGE >= HOLD_MS + FADE_MS || motion::reduced_motion() {
        hide();
    } else if let Some(visual) = ACTIVE.and_then(|index| LISTS[index].visual) {
        visual.show(&components::backend(), ((HOLD_MS + FADE_MS - AGE) * 255 / FADE_MS) as u8, opacity);
    }
}
