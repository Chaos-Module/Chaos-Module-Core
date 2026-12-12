//! Keep both surfaces alive during navigation or pagination.
use crate::{components, platform};
use chaos_ui::{motion::{Mode, Preset, Spring, ONE}, PagePush, PageStep, THEME};
use core::{ffi::c_void, ptr};

#[derive(Clone, Copy)]
pub(crate) struct Layers {
    pub background: *mut c_void,
    pub foreground: *mut c_void,
    pub fixed_backdrop: bool,
    /// The incoming lower page is newer when a Cube view pops. Clip its
    /// viewport to the exposed area so the outgoing page stays above it.
    pub clip: *mut c_void,
    pub pagination_clips: Option<[*mut c_void; 2]>,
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
        let (previous, next) = if forward { (self, incoming) } else { (incoming, self) };
        Layers {
            background: previous.canvas,
            foreground: next.canvas,
            fixed_backdrop: !forward && !pagination,
            clip: if forward || pagination { ptr::null_mut() } else { previous.clip },
            pagination_clips: pagination.then_some([previous.clip, next.clip]),
        }
    }
}

pub(crate) struct PageTransition {
    pub timer: *mut c_void,
    spring: Spring,
    layers: Layers,
    shade: *mut c_void,
    next_shade: *mut c_void,
    last_ms: Option<u32>,
}

impl PageTransition {
    pub(crate) unsafe fn begin(background: *mut c_void, foreground: *mut c_void,
        forward: bool, tick: platform::LvTimerCb) -> Option<Self>
    {
        let layers = Layers { background, foreground, fixed_backdrop: !forward,
            clip: ptr::null_mut(), pagination_clips: None };
        Self::with_layers(layers, forward, None, tick)
    }

    pub(crate) unsafe fn with_layers(layers: Layers, forward: bool,
        interrupted: Option<Spring>, tick: platform::LvTimerCb) -> Option<Self>
    {
        if crate::motion::reduced_motion() { return None; }
        let b = components::backend();
        let shade = chaos_ui::page_scrim(&b, layers.background);
        if shade.is_null() { return None; }
        let next_shade = if layers.pagination_clips.is_some() {
            let next = chaos_ui::page_scrim(&b, layers.foreground);
            if next.is_null() {
                platform::lvx_object_delete(shade);
                return None;
            }
            next
        } else {
            ptr::null_mut()
        };
        let timer = platform::lv_timer_create(tick, 16, core::ptr::null_mut());
        if timer.is_null() {
            platform::lvx_object_delete(shade);
            if !next_shade.is_null() { platform::lvx_object_delete(next_shade); }
            return None;
        }
        let spring = interrupted.unwrap_or_else(|| Spring::new(if forward { 0 } else { ONE }));
        let mut transition = Self { timer, spring, layers, shade, next_shade,
            last_ms: platform::motion_milliseconds() };
        transition.retarget(forward, transition.default_preset());
        transition.paint();
        Some(transition)
    }

    pub(crate) fn going_forward(&self) -> bool {
        self.spring.target() == ONE
    }

    pub(crate) fn redirect(&mut self, forward: bool) {
        if self.going_forward() == forward { return; }
        self.retarget(forward, self.default_preset());
    }

    pub(crate) fn redirect_quickly(&mut self, forward: bool) {
        if self.going_forward() == forward { return; }
        self.retarget(forward, Preset::Release);
    }

    /// An explicit next action can shorten the tail without changing the
    /// currently displayed position or rebuilding either surface.
    pub(crate) fn expedite(&mut self) {
        self.spring.retarget(self.spring.target(), Preset::Release, Mode::Full);
    }

    pub(crate) fn spring(&self) -> Spring { self.spring }

    pub(crate) unsafe fn follow_drag(&mut self, position: i32) {
        self.spring.follow(position.clamp(0, ONE), 0);
        self.paint();
    }

    pub(crate) fn release_drag(&mut self, back: bool, velocity: i32) {
        self.spring.follow(self.spring.value(), velocity);
        self.last_ms = unsafe { platform::motion_milliseconds() };
        self.retarget(!back, Preset::Release);
    }

    fn default_preset(&self) -> Preset {
        if self.layers.pagination_clips.is_some() { Preset::Layout } else { Preset::Navigation }
    }

    fn retarget(&mut self, forward: bool, preset: Preset) {
        // Keep the displayed position. Drop only the velocity pointing away
        // from the new destination so the next frame responds to the input.
        let velocity = self.spring.velocity();
        if (forward && velocity < 0) || (!forward && velocity > 0) {
            self.spring.follow(self.spring.value(), 0);
        }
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
        if let Some(clips) = self.layers.pagination_clips {
            self.paint_pagination(clips);
        } else {
            self.paint_push();
        }
    }

    #[inline(never)]
    unsafe fn paint_push(&self) {
        let b = components::backend();
        let frame = PagePush::at(self.spring.value());
        let backdrop_x = if self.layers.fixed_backdrop { 0 } else { frame.background_x };
        PagePush::place(&b, self.layers.background, backdrop_x);
        PagePush::place(&b, self.layers.foreground, frame.foreground_x);
        let clip = self.layers.clip;
        if !clip.is_null() {
            (b.object_set_size)(clip, frame.foreground_x.max(1), THEME.screen_h - THEME.header_h);
        }
        platform::lv_obj_set_style_bg_opa(self.shade, frame.shade, 0);
    }

    #[inline(never)]
    unsafe fn paint_pagination(&self, [previous_clip, next_clip]: [*mut c_void; 2]) {
        let b = components::backend();
        let frame = PageStep::at(self.spring.value());
        let content_height = THEME.screen_h - THEME.header_h;
        (b.object_set_size)(previous_clip, THEME.screen_w, frame.split_y.max(1));
        (b.object_set_size)(next_clip, THEME.screen_w, (content_height - frame.split_y).max(1));
        (b.object_align)(next_clip, chaos_ui::ALIGN_TOP_LEFT, 0, THEME.header_h + frame.split_y);
        (b.object_align)(self.layers.background, chaos_ui::ALIGN_TOP_LEFT, 0, frame.previous_y);
        (b.object_align)(self.layers.foreground, chaos_ui::ALIGN_TOP_LEFT, 0, frame.next_y - frame.split_y);
        platform::lv_obj_set_style_bg_opa(self.shade, frame.previous_shade, 0);
        platform::lv_obj_set_style_bg_opa(self.next_shade, frame.next_shade, 0);
    }

    pub(crate) unsafe fn finish(self) {
        let b = components::backend();
        PagePush::place(&b, self.layers.background, 0);
        PagePush::place(&b, self.layers.foreground, 0);
        if !self.layers.clip.is_null() {
            (b.object_set_size)(self.layers.clip, THEME.screen_w, THEME.screen_h - THEME.header_h);
        }
        if let Some(clips) = self.layers.pagination_clips {
            for clip in clips {
                (b.object_set_size)(clip, THEME.screen_w, THEME.screen_h - THEME.header_h);
                (b.object_align)(clip, chaos_ui::ALIGN_TOP_LEFT, 0, THEME.header_h);
            }
            platform::lvx_object_delete(self.next_shade);
        }
        platform::lv_timer_del(self.timer);
        platform::lvx_object_delete(self.shade);
    }
}
