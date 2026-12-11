//! Only the keyboard moves. The editor preview, heading and caller's position
//! stay stable. Candidate redraws retain the same panel motion.
use crate::{motion, platform};
use chaos_ui::motion::{Mode, Preset, Spring, ONE};
use core::{ffi::c_void, ptr};

const OFFSET: i32 = 26 * ONE;

#[derive(Clone, Copy)]
struct Panel {
    object: *mut c_void,
    rest_y: i32,
}

struct Slide {
    timer: *mut c_void,
    position: Spring,
    last_ms: Option<u32>,
}

static mut PANEL: Option<Panel> = None;
static mut SLIDE: Option<Slide> = None;
static mut OPENED: bool = false;

/// Called before destroying the last render. A completed input session keeps
/// its panel alive for dismissal, after its business callback has run.
pub(super) unsafe fn hold_for_dismissal(input: bool) -> bool {
    if input {
        PANEL = None;
        return false;
    }
    let panel = PANEL;
    if motion::reduced_motion() || panel.is_none() {
        reset();
        return false;
    }
    if let Some(slide) = (&mut *ptr::addr_of_mut!(SLIDE)).as_mut() {
        slide.position.retarget(OFFSET, Preset::Release, Mode::Full);
        return true;
    }
    if begin(0, OFFSET, Preset::Release) { return true; }
    reset();
    false
}

pub(super) unsafe fn attach(object: *mut c_void, rest_y: i32) {
    PANEL = Some(Panel { object, rest_y });
    if !OPENED && !motion::reduced_motion() { begin(OFFSET, 0, Preset::Keyboard); }
    OPENED = true;
    if let Some(slide) = (&*ptr::addr_of!(SLIDE)).as_ref() {
        draw(slide.position.value());
    }
}

pub(super) unsafe fn finish_render() {
    let panel = PANEL;
    if panel.is_none() { reset(); }
}

pub(super) unsafe fn closing() -> bool {
    (&*ptr::addr_of!(SLIDE)).as_ref().is_some_and(|slide| slide.position.target() == OFFSET)
}

unsafe fn begin(initial: i32, target: i32, preset: Preset) -> bool {
    let timer = platform::lv_timer_create(tick, 16, ptr::null_mut());
    if timer.is_null() { return false; }
    let mut position = Spring::new(initial);
    position.retarget(target, preset, Mode::Full);
    SLIDE = Some(Slide { timer, position, last_ms: platform::motion_milliseconds() });
    true
}

unsafe fn draw(position: i32) {
    if let Some(panel) = PANEL {
        let y = panel.rest_y + (position.clamp(0, OFFSET) + ONE / 2) / ONE;
        platform::lvx_object_align(panel.object, chaos_ui::ALIGN_TOP_LEFT, 0, y);
    }
}

unsafe fn stop() {
    if let Some(slide) = (*ptr::addr_of_mut!(SLIDE)).take() {
        platform::lv_timer_del(slide.timer);
    }
}

pub(super) unsafe fn reset() {
    stop();
    PANEL = None;
    OPENED = false;
}

unsafe extern "C" fn tick(timer: *mut c_void) {
    let Some(slide) = (&mut *ptr::addr_of_mut!(SLIDE)).as_mut() else { return; };
    if timer.is_null() || timer != slide.timer { return; }
    let now = platform::motion_milliseconds();
    let elapsed = now.zip(slide.last_ms).map_or(16, |(now, last)| now.wrapping_sub(last));
    slide.last_ms = now;
    let target = slide.position.target();
    let position = slide.position.advance(elapsed);
    if (position - target).abs() > ONE / 2 && !motion::reduced_motion() {
        draw(position);
        return;
    }
    draw(target);
    if target == OFFSET {
        reset();
        super::repaint();
    } else {
        stop();
    }
}
