//! Keep both surfaces alive during navigation.
use crate::{components, platform};
use chaos_ui::{motion::{Mode, Preset, Spring, ONE}, PagePush, THEME};
use core::ffi::c_void;

#[path = "page_transition/settling.rs"]
mod settling;
#[cfg(chaos_application_service)]
#[path = "page_transition/cadence.rs"]
mod cadence;
#[cfg(chaos_application_service)]
#[path = "page_transition/intervals.rs"]
pub(crate) mod intervals;

#[derive(Clone, Copy)]
pub(crate) struct Layers {
    pub background: *mut c_void,
    pub foreground: *mut c_void,
    /// Fixed-size viewport for the part of the rear canvas still exposed.
    pub clip: *mut c_void,
}

#[derive(Clone, Copy)]
pub(crate) struct PageLayer {
    pub clip: *mut c_void,
    pub canvas: *mut c_void,
}

impl PageLayer {
    pub(crate) unsafe fn create(surface: *mut c_void) -> Option<Self> {
        let backend = components::backend();
        let clip = chaos_ui::page_scrim(&backend, surface);
        if clip.is_null() { return None; }
        platform::lv_obj_set_style_bg_opa(clip, 0, 0);
        let canvas = chaos_ui::page_surface(&backend, clip);
        if canvas.is_null() {
            platform::lvx_object_delete(clip);
            return None;
        }
        #[cfg(chaos_n67_scoped_files)]
        crate::cube_runtime::n67::background(canvas);
        Some(Self { clip, canvas })
    }

    pub(crate) unsafe fn delete(self) {
        platform::lvx_object_delete(self.clip);
    }

    pub(crate) unsafe fn list(self) -> *mut c_void {
        let list = crate::core_pages::scrolling_body(self.canvas);
        crate::scroll_indicator::on_canvas(list, self.canvas);
        list
    }

    pub(crate) fn pair(self, incoming: Self, forward: bool) -> Layers {
        let (previous, next) = if forward { (self, incoming) } else { (incoming, self) };
        previous.behind(next)
    }

    pub(crate) fn behind(self, front: Self) -> Layers {
        Layers { background: self.canvas, foreground: front.canvas, clip: self.clip }
    }
}

/// Prioritize navigation while the finger moves or the spring advances.
/// A stationary held swipe still permits periodic visual service ticks.
#[cfg(not(chaos_lvgl8))]
pub(crate) unsafe fn animating() -> bool {
    crate::navigation::pending() || crate::cube_management::sliding()
        || (crate::cube_pages::transitioning() && !crate::navigation::dragging())
}

pub(crate) struct PageTransition {
    pub timer: *mut c_void,
    spring: Spring,
    preset: Preset,
    layers: Layers,
    shade: *mut c_void,
    last_ms: Option<u32>,
    #[cfg(chaos_application_service)]
    cadence: cadence::Cadence,
    painted: Option<PagePush>,
}

// All three surfaces originate in PageLayer::create, at (0, 0).
#[inline(always)]
unsafe fn place(surface: *mut c_void, x: i32) {
    #[cfg(chaos_application_service)]
    platform::p67_display::page_x(surface, x);
    #[cfg(not(chaos_application_service))]
    PagePush::place(&components::backend(), surface, x);
}

impl PageTransition {
    pub(crate) unsafe fn preparing() -> Option<u32> {
        if cfg!(chaos_application_service) { platform::motion_milliseconds() } else { None }
    }

    pub(crate) unsafe fn with_layers(layers: Layers, forward: bool,
        interrupted: Option<Spring>, preparing: Option<u32>, tick: platform::LvTimerCb) -> Option<Self>
    {
        if crate::motion::reduced_motion() { return None; }
        let shade = chaos_ui::page_scrim(&components::backend(), layers.background);
        if shade.is_null() { return None; }
        let last_ms = platform::motion_milliseconds();
        #[cfg(chaos_application_service)]
        let cadence = cadence::Cadence::attach(shade, last_ms);
        #[cfg(chaos_application_service)]
        let period = cadence.period();
        #[cfg(not(chaos_application_service))]
        let period = 16;
        let timer = platform::lv_timer_create(tick, period, core::ptr::null_mut());
        if timer.is_null() {
            platform::lvx_object_delete(shade);
            return None;
        }
        let spring = interrupted.unwrap_or_else(|| Spring::new(if forward { 0 } else { ONE }));
        let mut transition = Self { timer, spring, preset: Preset::Navigation, layers, shade,
            #[cfg(chaos_application_service)]
            cadence,
            last_ms, painted: None };
        let preset = Preset::Navigation;
        #[cfg(chaos_n67_scoped_files)]
        let preset = if crate::cube_runtime::n67::fast(forward) { Preset::Release } else { preset };
        transition.retarget(forward, preset);
        // Mounting a page can already occupy the display interval. Sample the
        // same spring on this first paint, crediting at most one frame. Never
        // jump ahead on a drag, a reversal, or a discontinuous device clock.
        if interrupted.is_none() {
            if let Some((start, now)) = preparing.zip(transition.last_ms) {
                let elapsed = now.wrapping_sub(start);
                if elapsed < 1_000 { transition.spring.advance(elapsed.min(15)); }
            }
        }
        transition.paint();
        Some(transition)
    }

    pub(crate) fn going_forward(&self) -> bool {
        self.spring.target() == ONE
    }

    pub(crate) fn redirect_quickly(&mut self, forward: bool) {
        if self.going_forward() == forward { return; }
        self.retarget(forward, Preset::Release);
    }

    /// An explicit next action can shorten the tail without changing the
    /// currently displayed position or rebuilding either surface.
    pub(crate) fn expedite(&mut self) {
        self.retarget(self.going_forward(), Preset::Release);
    }

    pub(crate) fn spring(&self) -> Spring { self.spring }

    pub(crate) unsafe fn follow_drag(&mut self, position: i32) {
        self.spring.follow(position.clamp(0, ONE), 0);
        self.paint();
    }

    pub(crate) fn release_drag(&mut self, back: bool, velocity: i32) {
        #[cfg(chaos_application_service)]
        self.cadence.released();
        self.spring.follow(self.spring.value(), velocity);
        self.last_ms = unsafe { platform::motion_milliseconds() };
        self.retarget(!back, Preset::Release);
    }

    fn retarget(&mut self, forward: bool, preset: Preset) {
        // Keep the displayed position. Drop only the velocity pointing away
        // from the new destination so the next frame responds to the input.
        let velocity = self.spring.velocity();
        if (forward && velocity < 0) || (!forward && velocity > 0) {
            self.spring.follow(self.spring.value(), 0);
        }
        self.preset = preset;
        self.spring.retarget(if forward { ONE } else { 0 }, preset, Mode::Full);
    }

    pub(crate) unsafe fn advance(&mut self) -> bool {
        if crate::motion::reduced_motion() { return true; }
        let now = platform::motion_milliseconds();
        let elapsed = match (now, self.last_ms) {
            (Some(now), Some(last)) => {
                let dt = now.wrapping_sub(last);
                // A coalesced wakeup must not restart the elapsed clock.
                #[cfg(chaos_application_service)]
                if !self.cadence.ready(dt) { return false; }
                dt
            }
            #[cfg(chaos_application_service)]
            _ => self.cadence.period(),
            #[cfg(not(chaos_application_service))]
            _ => 16,
        };
        self.last_ms = now;
        #[cfg(chaos_application_service)]
        self.cadence.record_draw();
        if settling::advance(&mut self.spring, self.preset, elapsed) { return true; }
        self.paint();
        false
    }

    unsafe fn paint(&mut self) {
        // Both pages use the same bounded progress even when the spring has
        // release velocity. The previous page can only approach x=0 from left.
        let frame = PagePush::at(self.spring.value());
        // Repeated drag samples and slow spring tails often round to the
        // same pixels. Avoid invalidating a whole page for an identical value.
        let old = self.painted.as_ref();
        // The viewport's right edge matches the incoming page pixel for
        // pixel. Counter-translate the canvas so its world position is still
        // background_x. Both surfaces stay full size, avoiding layout changes
        // and drawing text, gradients or the dimmer under the other page.
        let viewport_x = frame.foreground_x - THEME.screen_w;
        let rear_x = frame.background_x - viewport_x;
        if old.map_or(0, |p| p.background_x - (p.foreground_x - THEME.screen_w)) != rear_x {
            place(self.layers.background, rear_x);
        }
        if old.map_or(0, |p| p.foreground_x - THEME.screen_w) != viewport_x {
            place(self.layers.clip, viewport_x);
        }
        if old.map_or(0, |p| p.foreground_x) != frame.foreground_x {
            place(self.layers.foreground, frame.foreground_x);
        }
        if old.is_none_or(|p| p.shade != frame.shade) {
            platform::lv_obj_set_style_bg_opa(self.shade, frame.shade, 0);
        }
        #[cfg(chaos_application_service)]
        self.cadence.submitted();
        self.painted = Some(frame);
    }

    /// The parent stays mounted for a later return.
    pub(crate) unsafe fn finish(self) {
        self.restore(true, true);
    }

    /// The owner deletes the outgoing tree immediately after this call.
    /// Moving it back on screen would invalidate another full viewport.
    pub(crate) unsafe fn finish_removing_outgoing(self) {
        let forward = self.going_forward();
        self.restore(!forward, forward);
    }

    unsafe fn restore(self, keep_rear: bool, keep_front: bool) {
        platform::lv_timer_del(self.timer);
        if let Some(frame) = self.painted {
            let viewport_x = frame.foreground_x - THEME.screen_w;
            if keep_rear && frame.background_x != viewport_x {
                place(self.layers.background, 0);
            }
            if keep_rear && viewport_x != 0 {
                place(self.layers.clip, 0);
            }
            if keep_front && frame.foreground_x != 0 {
                place(self.layers.foreground, 0);
            }
        }
        // A retiring rear tree already owns the scrim. Let the parent's
        // recursive deletion retire it in the same motion registry pass.
        if keep_rear { platform::lvx_object_delete(self.shade); }
    }
}
