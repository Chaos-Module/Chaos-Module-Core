//! The input panel rises from the bottom while its editor becomes visible.
//! The heading and text geometry stay stable across redraws.
use super::transition::Retired;
use crate::{components, motion, platform};
use chaos_ui::motion::{Mode, Preset, Spring, ONE};
use chaos_ui::{KeyboardPlacement, KeyboardReturn, KeyboardReveal, FLAG_HIDDEN, THEME};
use core::{ffi::c_void, ptr};

#[derive(Clone, Copy)]
struct Panel {
    page: *mut c_void,
    object: *mut c_void,
    body: *mut c_void,
    composer: *mut c_void,
    collapsed: bool,
    editor_scrim: *mut c_void,
    rest_y: i32,
}

impl Panel {
    fn travel(self) -> i32 {
        (THEME.screen_h - self.rest_y) * ONE
    }

    unsafe fn draw(&mut self, y: i32, shade: u8) {
        platform::lvx_object_align(self.object, chaos_ui::ALIGN_TOP_LEFT, 0, y);
        let placement = KeyboardPlacement::at(self.rest_y, y);
        if !self.composer.is_null() {
            platform::lvx_object_align(self.composer, chaos_ui::ALIGN_TOP_LEFT, 0, placement.composer_y);
            if self.collapsed && y == THEME.screen_h {
                platform::lvx_object_add_flag(self.object, FLAG_HIDDEN);
            } else {
                platform::lv_obj_clear_flag(self.object, FLAG_HIDDEN);
            }
        } else {
            platform::lvx_object_align(self.body, chaos_ui::ALIGN_TOP_LEFT, 0, placement.editor_y);
        }
        if self.editor_scrim.is_null() && shade > 0 {
            let backend = components::backend();
            self.editor_scrim = chaos_ui::content_scrim(&backend, self.page);
            if !self.editor_scrim.is_null() {
                (backend.object_set_size)(self.editor_scrim, THEME.screen_w, self.rest_y - THEME.header_h);
            }
        }
        if !self.editor_scrim.is_null() {
            platform::lv_obj_set_style_bg_opa(self.editor_scrim, shade, 0);
        }
    }
}

struct Slide {
    timer: *mut c_void,
    position: Spring,
    last_ms: Option<u32>,
}

pub(super) struct Departure {
    panel: Panel,
    position: Spring,
}

struct Handoff {
    panel: Panel,
    incoming: *mut c_void,
    caller_scrim: *mut c_void,
    start_offset: i32,
    pending_back: bool,
    _outgoing: Retired,
}

static mut PANEL: Option<Panel> = None;
static mut SLIDE: Option<Slide> = None;
static mut HANDOFF: Option<Handoff> = None;
// The prior endpoint survives only same-session tool and text repaints.
static mut ENDPOINT: Option<i32> = None;

/// Detach input motion before the caller's refreshed UI is rendered. The
/// leaving surface remains owned by the render until the handoff starts.
pub(super) unsafe fn take_departure(input: bool) -> Option<Departure> {
    let panel = (*ptr::addr_of_mut!(PANEL)).take();
    if input { return None; }
    let Some(panel) = panel else {
        reset();
        return None;
    };
    let position = take_slide().unwrap_or_else(|| Spring::new(ENDPOINT.unwrap_or(0)));
    ENDPOINT = None;
    if motion::reduced_motion() || position.value() >= panel.travel() && panel.collapsed {
        return None;
    }
    Some(Departure { panel, position })
}

pub(super) unsafe fn return_to(departure: Departure, outgoing: Retired, incoming: *mut c_void) {
    let caller_scrim = chaos_ui::content_scrim(&components::backend(), incoming);
    if caller_scrim.is_null() { return; }
    let start_offset = departure.position.value();
    if !begin(departure.position, departure.panel.travel()) {
        platform::lvx_object_delete(caller_scrim);
        return;
    }
    HANDOFF = Some(Handoff {
        panel: departure.panel, incoming, caller_scrim, start_offset, pending_back: false,
        _outgoing: outgoing,
    });
    draw(start_offset);
}

pub(super) unsafe fn attach(page: *mut c_void, object: *mut c_void, body: *mut c_void,
    composer: *mut c_void, rest_y: i32, collapsed: bool) {
    let panel = Panel { page, object, body, composer, collapsed, editor_scrim: ptr::null_mut(), rest_y };
    let target = if collapsed { panel.travel() } else { 0 };
    let prior = ENDPOINT;
    ENDPOINT = Some(target);
    PANEL = Some(panel);
    if motion::reduced_motion() {
        take_slide();
    } else if prior != Some(target) {
        // Reverse the running spring in place. Rebuilding a page for a keypress
        // must neither restart travel nor keep references to its retired tree.
        if let Some(slide) = (&mut *ptr::addr_of_mut!(SLIDE)).as_mut() {
            slide.position.retarget(target, Preset::Keyboard, Mode::Full);
        } else {
            begin(Spring::new(prior.unwrap_or(panel.travel())), target);
        }
    }
    let position = (&*ptr::addr_of!(SLIDE)).as_ref().map_or(target, |s| s.position.value());
    draw(position);
}

pub(super) unsafe fn finish_render() {
    let panel = PANEL;
    if panel.is_none() && !closing() { reset(); }
}

pub(super) unsafe fn closing() -> bool {
    (&*ptr::addr_of!(HANDOFF)).is_some()
}

/// Keep both trees alive through the current input callback. A second Back
/// shortens the remaining slide, then continues from the restored caller.
pub(super) unsafe fn queue_back() -> bool {
    let Some(handoff) = (&mut *ptr::addr_of_mut!(HANDOFF)).as_mut() else { return false; };
    if !handoff.pending_back {
        handoff.pending_back = true;
        if let Some(slide) = (&mut *ptr::addr_of_mut!(SLIDE)).as_mut() {
            slide.position.retarget(handoff.panel.travel(), Preset::Release, Mode::Full);
        }
    }
    true
}

unsafe fn begin(mut position: Spring, target: i32) -> bool {
    let timer = platform::lv_timer_create(tick, 16, ptr::null_mut());
    if timer.is_null() { return false; }
    position.retarget(target, Preset::Keyboard, Mode::Full);
    SLIDE = Some(Slide { timer, position, last_ms: platform::motion_milliseconds() });
    true
}

unsafe fn draw(position: i32) {
    if let Some(handoff) = (&mut *ptr::addr_of_mut!(HANDOFF)).as_mut() {
        let frame = KeyboardReturn::at(handoff.panel.rest_y, handoff.start_offset, position);
        handoff.panel.draw(frame.panel_y, frame.editor_shade);
        (components::backend().object_set_size)(handoff.incoming, THEME.screen_w, frame.panel_y);
        if frame.caller_visible {
            platform::lv_obj_clear_flag(handoff.incoming, FLAG_HIDDEN);
        } else {
            platform::lvx_object_add_flag(handoff.incoming, FLAG_HIDDEN);
        }
        platform::lv_obj_set_style_bg_opa(handoff.caller_scrim, frame.caller_shade, 0);
    } else if let Some(panel) = (&mut *ptr::addr_of_mut!(PANEL)).as_mut() {
        let frame = KeyboardReveal::at(panel.rest_y, position);
        // The conversation stays legible while its keyboard is folded.
        panel.draw(frame.panel_y, if panel.composer.is_null() { frame.editor_shade } else { 0 });
    }
}

unsafe fn take_slide() -> Option<Spring> {
    let slide = (*ptr::addr_of_mut!(SLIDE)).take()?;
    platform::lv_timer_del(slide.timer);
    Some(slide.position)
}

unsafe fn stop() {
    take_slide();
    if let Some(panel) = (&mut *ptr::addr_of_mut!(PANEL)).as_mut() {
        let scrim = ptr::replace(&mut panel.editor_scrim, ptr::null_mut());
        if !scrim.is_null() { platform::lvx_object_delete(scrim); }
    }
}

pub(super) unsafe fn reset() {
    stop();
    if let Some(handoff) = (*ptr::addr_of_mut!(HANDOFF)).take() {
        (components::backend().object_set_size)(handoff.incoming, THEME.screen_w, THEME.screen_h);
        platform::lv_obj_clear_flag(handoff.incoming, FLAG_HIDDEN);
        platform::lvx_object_delete(handoff.caller_scrim);
    }
    PANEL = None;
    ENDPOINT = None;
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
    if let Some(handoff) = (&*ptr::addr_of!(HANDOFF)).as_ref() {
        let pending_back = handoff.pending_back;
        reset();
        super::repaint();
        if pending_back && !super::back_within_tools() {
            crate::core_pages::back();
        }
    } else {
        stop();
    }
}
