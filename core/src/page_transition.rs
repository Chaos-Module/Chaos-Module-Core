//! Keep both surfaces alive during navigation or pagination.
use crate::{components, platform};
use chaos_ui::{motion::{Mode, Preset, Spring, ONE}, PagePush, PageStep, THEME};
use core::{ffi::c_void, ptr};

#[derive(Clone, Copy)]
pub(crate) struct Layers {
    pub background: *mut c_void,
    pub foreground: *mut c_void,
    /// The incoming lower page is newer when a Cube view pops. Clip its
    /// viewport to the exposed area so the outgoing page stays above it.
    pub clip: *mut c_void,
    pub pagination: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct ContentLayer {
    pub clip: *mut c_void,
    canvas: *mut c_void,
}

impl ContentLayer {
    pub(crate) unsafe fn create(surface: *mut c_void) -> Option<Self> {
        let backend = components::backend();
        let clip = chaos_ui::content_scrim(&backend, surface);
        if clip.is_null() { return None; }
        platform::lv_obj_set_style_bg_opa(clip, 0, 0);
        let canvas = chaos_ui::page_surface(&backend, clip);
        if canvas.is_null() {
            platform::lvx_object_delete(clip);
            return None;
        }
        (backend.object_set_size)(canvas, THEME.screen_w, THEME.screen_h - THEME.header_h);
        Some(Self { clip, canvas })
    }

    pub(crate) unsafe fn list(self) -> *mut c_void {
        let list = crate::core_pages::body(self.canvas);
        if !list.is_null() {
            platform::lvx_object_align(list, chaos_ui::ALIGN_TOP_LEFT, 0, 0);
        }
        list
    }

    pub(crate) fn pair(self, incoming: Self, forward: bool, pagination: bool) -> Layers {
        if forward {
            Layers { background: self.canvas, foreground: incoming.canvas,
                clip: ptr::null_mut(), pagination }
        } else {
            Layers { background: incoming.canvas, foreground: self.canvas,
                clip: incoming.clip, pagination }
        }
    }
}

pub(crate) struct PageTransition {
    pub timer: *mut c_void,
    spring: Spring,
    layers: Layers,
    shade: *mut c_void,
    last_ms: Option<u32>,
}

impl PageTransition {
    pub(crate) unsafe fn begin(background: *mut c_void, foreground: *mut c_void,
        forward: bool, tick: platform::LvTimerCb) -> Option<Self>
    {
        let layers = Layers { background, foreground, clip: ptr::null_mut(), pagination: false };
        Self::with_layers(layers, forward, None, tick)
    }

    pub(crate) unsafe fn with_layers(layers: Layers, forward: bool,
        interrupted: Option<Spring>, tick: platform::LvTimerCb) -> Option<Self>
    {
        if crate::motion::reduced_motion() { return None; }
        let shade = if layers.pagination { ptr::null_mut() } else {
            let shade = chaos_ui::page_scrim(&components::backend(), layers.background);
            if shade.is_null() { return None; }
            shade
        };
        let timer = platform::lv_timer_create(tick, 16, core::ptr::null_mut());
        if timer.is_null() {
            if !shade.is_null() { platform::lvx_object_delete(shade); }
            return None;
        }
        let spring = interrupted.unwrap_or_else(|| Spring::new(if forward { 0 } else { ONE }));
        let mut transition = Self { timer, spring, layers, shade,
            last_ms: platform::motion_milliseconds() };
        transition.retarget(forward);
        transition.paint();
        Some(transition)
    }

    pub(crate) fn going_forward(&self) -> bool {
        self.spring.target() == ONE
    }

    pub(crate) fn redirect(&mut self, forward: bool) {
        if self.going_forward() == forward { return; }
        self.retarget(forward);
    }

    pub(crate) fn spring(&self) -> Spring { self.spring }

    fn retarget(&mut self, forward: bool) {
        // Keep the displayed position. Drop only the velocity pointing away
        // from the new destination so the next frame responds to the input.
        let velocity = self.spring.velocity();
        if (forward && velocity < 0) || (!forward && velocity > 0) {
            self.spring.follow(self.spring.value(), 0);
        }
        let preset = if self.layers.pagination { Preset::Layout } else { Preset::Navigation };
        self.spring.retarget(if forward { ONE } else { 0 }, preset, Mode::Full);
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
        let b = components::backend();
        let clip = self.layers.clip;
        let content_height = THEME.screen_h - THEME.header_h;
        if self.layers.pagination {
            let frame = PageStep::at(self.spring.value());
            (b.object_align)(self.layers.background, chaos_ui::ALIGN_TOP_LEFT, 0, frame.previous_y);
            (b.object_align)(self.layers.foreground, chaos_ui::ALIGN_TOP_LEFT, 0, frame.next_y);
            if !clip.is_null() {
                (b.object_set_size)(clip, THEME.screen_w, frame.next_y.clamp(1, content_height));
            }
        } else {
            let frame = PagePush::at(self.spring.value());
            PagePush::place(&b, self.layers.background, frame.background_x);
            PagePush::place(&b, self.layers.foreground, frame.foreground_x);
            if !clip.is_null() {
                (b.object_set_size)(clip, frame.foreground_x.max(1), content_height);
            }
            platform::lv_obj_set_style_bg_opa(self.shade, frame.shade, 0);
        }
    }

    pub(crate) unsafe fn finish(self) {
        let b = components::backend();
        PagePush::place(&b, self.layers.background, 0);
        PagePush::place(&b, self.layers.foreground, 0);
        if !self.layers.clip.is_null() {
            (b.object_set_size)(self.layers.clip, THEME.screen_w, THEME.screen_h - THEME.header_h);
        }
        platform::lv_timer_del(self.timer);
        if !self.shade.is_null() { platform::lvx_object_delete(self.shade); }
    }
}
