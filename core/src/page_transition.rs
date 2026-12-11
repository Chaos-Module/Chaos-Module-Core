//! One clock and two real LVGL layers for every page push and pop.
use crate::{components, platform};
#[cfg(chaos_target_generated)]
use chaos_ui::{motion::{Mode, Preset, Spring, ONE}, PagePush, THEME};
use core::ffi::c_void;

#[derive(Clone, Copy)]
pub(crate) struct Layer {
    pub viewport: *mut c_void,
    pub surface: *mut c_void,
}

impl Layer {
    pub(crate) unsafe fn create(parent: *mut c_void) -> Option<Self> {
        let b = components::backend();
        let viewport = chaos_ui::page_scrim(&b, parent);
        if viewport.is_null() { return None; }
        platform::lv_obj_set_style_bg_opa(viewport, 0, 0);
        let surface = chaos_ui::page_surface(&b, viewport);
        if surface.is_null() {
            platform::lvx_object_delete(viewport);
            return None;
        }
        Some(Self { viewport, surface })
    }
}

#[cfg(chaos_target_generated)]
pub(crate) struct PageTransition {
    pub timer: *mut c_void,
    pub spring: Spring,
    background: Layer,
    foreground: Layer,
    clip_background: bool,
    shade: *mut c_void,
    last_ms: Option<u32>,
}

#[cfg(chaos_target_generated)]
impl PageTransition {
    pub(crate) unsafe fn begin(background: Layer, foreground: Layer, clip_background: bool,
        spring: Spring, tick: platform::LvTimerCb) -> Option<Self>
    {
        if crate::motion::reduced_motion() { return None; }
        let shade = chaos_ui::page_scrim(&components::backend(), background.surface);
        if shade.is_null() { return None; }
        let timer = platform::lv_timer_create(tick, 16, core::ptr::null_mut());
        if timer.is_null() {
            platform::lvx_object_delete(shade);
            return None;
        }
        let transition = Self { timer, spring, background, foreground, clip_background, shade,
            last_ms: platform::motion_milliseconds() };
        transition.paint();
        Some(transition)
    }

    pub(crate) fn spring(forward: bool, interrupted: Option<Spring>) -> Spring {
        let mut spring = interrupted.unwrap_or_else(|| Spring::new(if forward { 0 } else { ONE }));
        spring.retarget(if forward { ONE } else { 0 }, Preset::Navigation, Mode::Full);
        spring
    }

    pub(crate) unsafe fn advance(&mut self) -> bool {
        let now = platform::motion_milliseconds();
        let elapsed = match (now, self.last_ms) {
            (Some(now), Some(last)) => now.wrapping_sub(last),
            _ => 16,
        };
        self.last_ms = now;
        let position = self.spring.advance(elapsed);
        if (position - self.spring.target()).abs() <= ONE / 64 || crate::motion::reduced_motion() {
            return true;
        }
        self.paint();
        false
    }

    unsafe fn paint(&self) {
        let frame = PagePush::at(self.spring.value());
        let b = components::backend();
        PagePush::place(&b, self.background.surface, frame.background_x);
        PagePush::place(&b, self.foreground.surface, frame.foreground_x);
        if self.clip_background {
            (b.object_set_size)(self.background.viewport, frame.foreground_x.max(1), THEME.screen_h);
        }
        platform::lv_obj_set_style_bg_opa(self.shade, frame.shade, 0);
    }

    pub(crate) unsafe fn finish(self) {
        let b = components::backend();
        if self.clip_background {
            (b.object_set_size)(self.background.viewport, THEME.screen_w, THEME.screen_h);
        }
        PagePush::place(&b, self.background.surface, 0);
        PagePush::place(&b, self.foreground.surface, 0);
        platform::lv_timer_del(self.timer);
        platform::lvx_object_delete(self.shade);
    }
}
