//! The input panel rises from the bottom while its editor becomes visible.
//! The heading and text geometry stay stable across redraws.
use crate::{motion, platform};
use chaos_ui::motion::{Mode, Preset, Spring, ONE};
use chaos_ui::{KeyboardReveal, THEME};
use core::{ffi::c_void, ptr};

#[derive(Clone, Copy)]
struct Panel {
    page: *mut c_void,
    object: *mut c_void,
    editor_scrim: *mut c_void,
    rest_y: i32,
}

impl Panel {
    fn travel(self) -> i32 {
        (THEME.screen_h - self.rest_y) * ONE
    }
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
    let Some(panel) = PANEL else {
        reset();
        return false;
    };
    if motion::reduced_motion() {
        reset();
        return false;
    }
    let target = panel.travel();
    if let Some(slide) = (&mut *ptr::addr_of_mut!(SLIDE)).as_mut() {
        slide.position.retarget(target, Preset::Keyboard, Mode::Full);
        return true;
    }
    if begin(0, target) { return true; }
    reset();
    false
}

pub(super) unsafe fn attach(page: *mut c_void, object: *mut c_void, rest_y: i32) {
    let panel = Panel { page, object, editor_scrim: ptr::null_mut(), rest_y };
    PANEL = Some(panel);
    if !OPENED && !motion::reduced_motion() { begin(panel.travel(), 0); }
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
    (&*ptr::addr_of!(SLIDE)).as_ref().is_some_and(|slide| slide.position.target() != 0)
}

unsafe fn begin(initial: i32, target: i32) -> bool {
    let timer = platform::lv_timer_create(tick, 16, ptr::null_mut());
    if timer.is_null() { return false; }
    let mut position = Spring::new(initial);
    position.retarget(target, Preset::Keyboard, Mode::Full);
    SLIDE = Some(Slide { timer, position, last_ms: platform::motion_milliseconds() });
    true
}

unsafe fn draw(position: i32) {
    let Some(panel) = (&mut *ptr::addr_of_mut!(PANEL)).as_mut() else { return; };
    let frame = KeyboardReveal::at(panel.rest_y, position);
    platform::lvx_object_align(panel.object, chaos_ui::ALIGN_TOP_LEFT, 0, frame.panel_y);
    if panel.editor_scrim.is_null() && frame.editor_shade > 0 {
        let backend = crate::components::backend();
        panel.editor_scrim = chaos_ui::content_scrim(&backend, panel.page);
        if !panel.editor_scrim.is_null() {
            (backend.object_set_size)(panel.editor_scrim, THEME.screen_w, panel.rest_y - THEME.header_h);
        }
    }
    if !panel.editor_scrim.is_null() {
        platform::lv_obj_set_style_bg_opa(panel.editor_scrim, frame.editor_shade, 0);
    }
}

unsafe fn stop() {
    if let Some(slide) = (*ptr::addr_of_mut!(SLIDE)).take() {
        platform::lv_timer_del(slide.timer);
    }
    if let Some(panel) = (&mut *ptr::addr_of_mut!(PANEL)).as_mut() {
        let scrim = ptr::replace(&mut panel.editor_scrim, ptr::null_mut());
        if !scrim.is_null() { platform::lvx_object_delete(scrim); }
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
    if (position - target).abs() > 2 * ONE && !motion::reduced_motion() {
        draw(position);
        return;
    }
    draw(target);
    if target != 0 {
        reset();
        super::repaint();
    } else {
        stop();
    }
}
