//! The launcher keeps both surfaces alive during a push or pop.
use crate::{components, platform};
use chaos_ui::{motion::{Mode, Preset, Spring, ONE}, PagePush};
use core::ffi::c_void;

pub(crate) struct PageTransition {
    pub timer: *mut c_void,
    spring: Spring,
    background: *mut c_void,
    foreground: *mut c_void,
    shade: *mut c_void,
    last_ms: Option<u32>,
}

impl PageTransition {
    pub(crate) unsafe fn begin(background: *mut c_void, foreground: *mut c_void,
        forward: bool, tick: platform::LvTimerCb) -> Option<Self>
    {
        if crate::motion::reduced_motion() { return None; }
        let shade = chaos_ui::page_scrim(&components::backend(), background);
        if shade.is_null() { return None; }
        let timer = platform::lv_timer_create(tick, 16, core::ptr::null_mut());
        if timer.is_null() {
            platform::lvx_object_delete(shade);
            return None;
        }
        let mut spring = Spring::new(if forward { 0 } else { ONE });
        spring.retarget(if forward { ONE } else { 0 }, Preset::Navigation, Mode::Full);
        let transition = Self { timer, spring, background, foreground, shade,
            last_ms: platform::motion_milliseconds() };
        transition.paint();
        Some(transition)
    }

    pub(crate) fn going_forward(&self) -> bool {
        self.spring.target() == ONE
    }

    pub(crate) fn redirect(&mut self, forward: bool) {
        if self.going_forward() == forward { return; }
        // Keep the displayed position. Drop only the velocity pointing away
        // from the new destination so the next frame responds to the input.
        let velocity = self.spring.velocity();
        if (forward && velocity < 0) || (!forward && velocity > 0) {
            self.spring.follow(self.spring.value(), 0);
        }
        self.spring.retarget(if forward { ONE } else { 0 }, Preset::Navigation, Mode::Full);
    }

    pub(crate) unsafe fn advance(&mut self) -> bool {
        let now = platform::motion_milliseconds();
        let elapsed = match (now, self.last_ms) {
            (Some(now), Some(last)) => now.wrapping_sub(last),
            _ => 16,
        };
        self.last_ms = now;
        let position = self.spring.advance(elapsed);
        let near_end = (position - self.spring.target()).abs() <= ONE / 64
            && self.spring.velocity().abs() <= i64::from(ONE / 2);
        if near_end || crate::motion::reduced_motion() {
            return true;
        }
        self.paint();
        false
    }

    unsafe fn paint(&self) {
        let frame = PagePush::at(self.spring.value());
        let b = components::backend();
        PagePush::place(&b, self.background, frame.background_x);
        PagePush::place(&b, self.foreground, frame.foreground_x);
        platform::lv_obj_set_style_bg_opa(self.shade, frame.shade, 0);
    }

    pub(crate) unsafe fn finish(self) {
        let b = components::backend();
        PagePush::place(&b, self.background, 0);
        PagePush::place(&b, self.foreground, 0);
        platform::lv_timer_del(self.timer);
        platform::lvx_object_delete(self.shade);
    }
}
