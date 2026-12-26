//! Translate ordinary Chaos routes while the current pointer owns the drag.
use super::{start_transition, DEPTH, FOLLOW_UP, PENDING, STACK, SWIPE_EDGE, TRANSITION};
use crate::{core_pages, motion, platform};
use chaos_ui::{motion::ONE, THEME};
use core::{ffi::c_void, ptr};

const SLOP: i32 = 12;
const COMMIT_DISTANCE: i32 = THEME.screen_w * 36 / 100;
const FLING_SPEED: i32 = 620;

struct Drag {
    object: *mut c_void,
    origin: (i32, i32),
    start: Option<i32>,
    last_x: i32,
    last_ms: u32,
    moved_at: Option<u32>,
    speed: i32,
    vertical: bool,
}

static mut DRAG: Option<Drag> = None;

pub(super) unsafe fn owns_pointer() -> bool { (&*ptr::addr_of!(DRAG)).is_some() }

pub(super) unsafe fn tracking() -> bool {
    (&*ptr::addr_of!(DRAG)).as_ref().is_some_and(|drag| drag.start.is_some())
}

// Repeated samples at a stationary finger reset the velocity estimator,
// but must not hold off visual services indefinitely. This is not a delay
// on the gesture itself. The next changed coordinate is painted immediately.
#[cfg(not(chaos_lvgl8))]
pub(super) unsafe fn recent_input() -> bool {
    let Some(drag) = (&*ptr::addr_of!(DRAG)).as_ref() else { return false; };
    !drag.vertical && drag.moved_at.zip(platform::motion_milliseconds())
        .is_some_and(|(last, now)| now.wrapping_sub(last) < 100)
}

unsafe fn can_start(object: *mut c_void) -> bool {
    if !crate::agreement::accepted() { return false; }
    if DEPTH == 0 || (*ptr::addr_of!(PENDING)).is_some() || motion::reduced_motion() { return false; }
    if (&*ptr::addr_of!(TRANSITION)).as_ref().is_some_and(|route| !route.going_forward()) {
        return false;
    }
    let page = STACK[DEPTH];
    let id = (*page.descriptor).page_id;
    // Direct shortcuts have the same live parent as ordinary host pages.
    // Nested Cube navigation and the matched manager keep their own Back.
    if id == crate::cube_management::PAGE_ID
        || (id == core_pages::TOOLS_ID && !crate::cube_pages::can_drag_to_parent())
    {
        return false;
    }
    object == SWIPE_EDGE || object == page.layer.canvas || motion::in_tree(object, page.layer.canvas)
}

pub(crate) unsafe fn pointer_event(event: *mut c_void) -> bool {
    #[cfg(chaos_n67_scoped_files)]
    super::n67::touch(event);
    let object = platform::motion_event_object(event);
    let code = platform::lv_event_get_code(event);
    match code {
        1 if !owns_pointer() && can_start(object) => {
            let Some(origin) = platform::touch_point(event) else { return false; };
            let moved_at = platform::motion_milliseconds();
            DRAG = Some(Drag { object, origin, start: None, last_x: origin.0,
                moved_at, last_ms: moved_at.unwrap_or(0), speed: 0, vertical: false });
            platform::lvx_object_add_flag(object, super::PRESS_LOCK);
            true
        }
        2 | 3 | 8 if (&*ptr::addr_of!(DRAG)).as_ref().is_some_and(|drag| drag.object == object) => {
            if code == 2 {
                if let Some(point) = platform::touch_point(event) { move_pointer(point); }
            } else {
                release(code == 8);
            }
            true
        }
        _ => false,
    }
}

unsafe fn move_pointer((x, y): (i32, i32)) {
    let drag = (&mut *ptr::addr_of_mut!(DRAG)).as_mut().unwrap();
    if drag.vertical { return; }
    let dx = x - drag.origin.0;
    let dy = (y - drag.origin.1).abs();
    let sample = platform::motion_milliseconds();
    let now = sample.unwrap_or(drag.last_ms);
    let elapsed = now.wrapping_sub(drag.last_ms);
    let moved = drag.last_x != x;
    if moved { drag.moved_at = sample; }
    if moved || elapsed >= 80 {
        drag.speed = (x - drag.last_x) * 1_000 / elapsed.clamp(8, 100) as i32;
        drag.last_x = x;
        drag.last_ms = now;
    }
    if drag.start.is_none() {
        if dy >= SLOP && dy > dx.abs() { drag.vertical = true; return; }
        if dx < SLOP || dx < 2 * dy { return; }
        if (&*ptr::addr_of!(TRANSITION)).is_none() && !start_transition(false, None) {
            super::show_layers(true);
            drag.vertical = true;
            return;
        }
        drag.start = (&*ptr::addr_of!(TRANSITION)).as_ref().map(|route| route.spring().value());
        FOLLOW_UP = None;
        motion::cancel_tap();
    } else if !moved {
        return;
    }
    if let (Some(start), Some(route)) = (drag.start, (&mut *ptr::addr_of_mut!(TRANSITION)).as_mut()) {
        route.follow_drag(start - dx.saturating_sub(SLOP).max(0) * ONE / THEME.screen_w);
    }
}

unsafe fn release(allow_back: bool) {
    let Some(drag) = (*ptr::addr_of_mut!(DRAG)).take() else { return; };
    if drag.start.is_none() { return; }
    let elapsed = platform::motion_milliseconds().unwrap_or(drag.last_ms).wrapping_sub(drag.last_ms);
    let speed = if elapsed < 80 { drag.speed.clamp(-1_400, 1_400) } else { 0 };
    let distance = drag.last_x - drag.origin.0;
    let back = allow_back && (distance >= COMMIT_DISTANCE || (distance >= 30 && speed >= FLING_SPEED));
    if let Some(route) = (&mut *ptr::addr_of_mut!(TRANSITION)).as_mut() {
        route.release_drag(back, -speed * ONE / THEME.screen_w);
    }
}

pub(super) unsafe fn cancel() { release(false); }
