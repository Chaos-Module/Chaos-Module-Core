//! A module card connects both pages. This state belongs to the management
//! page, and both source trees remain alive until the transition settles.
use crate::{components, platform};
use chaos_ui::motion::{Mode, Preset, Spring, ONE};
use chaos_ui::{CardAnchor, CardTransition, InfoCard, FLAG_HIDDEN};
use core::{ffi::c_void, ptr};

#[derive(Clone, Copy)]
pub(super) struct Endpoint {
    surface: *mut c_void,
    title: *mut c_void,
    value: *mut c_void,
    rect: CardAnchor,
}

impl Endpoint {
    pub(super) unsafe fn visible(
        content: *mut c_void,
        info: &InfoCard,
        y: i32,
        height: i32,
    ) -> Option<Self> {
        if content.is_null() || info.surface.is_null() || info.title.is_null() {
            return None;
        }
        let rect = CardAnchor {
            y: y.saturating_sub(platform::list_scroll_y(content)),
            height,
        };
        rect.title_visible().then_some(Self {
            surface: info.surface,
            title: info.title,
            value: info.value,
            rect,
        })
    }

    unsafe fn set_visible(self, visible: bool) {
        platform::lv_obj_set_style_bg_opa(self.surface, if visible { 255 } else { 0 }, 0);
        set_visible(self.title, visible);
        set_visible(self.value, visible);
    }
}

pub(super) struct Transition {
    pub timer: *mut c_void,
    visual: CardTransition,
    list: *mut c_void,
    details: *mut c_void,
    from: Endpoint,
    to: Endpoint,
    spring: Spring,
    last_ms: Option<u32>,
    details_visible: bool,
}

impl Transition {
    pub(super) unsafe fn begin(
        root: *mut c_void,
        list: *mut c_void,
        details: *mut c_void,
        from: Endpoint,
        to: Endpoint,
        title: &[u8],
        state: &[u8],
        forward: bool,
        tick: platform::LvTimerCb,
    ) -> Option<Self> {
        let visual = CardTransition::create(&components::backend(), root, title, state);
        if visual.card.is_null() {
            if !visual.overlay.is_null() { platform::lvx_object_delete(visual.overlay); }
            return None;
        }
        let timer = platform::lv_timer_create(tick, 16, ptr::null_mut());
        if timer.is_null() {
            platform::lvx_object_delete(visual.overlay);
            return None;
        }
        let mut spring = Spring::new(if forward { 0 } else { ONE });
        spring.retarget(if forward { ONE } else { 0 }, Preset::Navigation, Mode::Full);
        let transition = Self {
            timer, visual, list, details, from, to, spring,
            last_ms: platform::motion_milliseconds(),
            details_visible: !forward,
        };
        from.set_visible(false);
        to.set_visible(false);
        transition.show_layer(!forward);
        transition.draw();
        Some(transition)
    }

    pub(super) fn reverse(&mut self) {
        if self.spring.target() != 0 {
            self.spring.retarget(0, Preset::Navigation, Mode::Full);
        }
    }

    pub(super) fn accepts_details_action(&self) -> bool {
        self.details_visible && self.spring.target() == ONE
    }

    pub(super) unsafe fn advance(&mut self) -> bool {
        let now = platform::motion_milliseconds();
        let elapsed = match (now, self.last_ms) {
            (Some(now), Some(previous)) => now.wrapping_sub(previous),
            _ => 16,
        };
        self.last_ms = now;
        let position = self.spring.advance(elapsed);
        let details_visible = position >= ONE / 2;
        if details_visible != self.details_visible {
            self.details_visible = details_visible;
            self.show_layer(details_visible);
        }
        self.draw();
        // Once the two drawings differ by only a few pixels, hand over to the
        // live page instead of extending the transition for the spring's tail.
        (position - self.spring.target()).abs() <= ONE / 64
    }

    unsafe fn show_layer(&self, details: bool) {
        set_visible(self.list, !details);
        set_visible(self.details, details);
    }

    unsafe fn draw(&self) {
        let opacity = self.visual.draw(
            &components::backend(), self.from.rect, self.to.rect, self.spring.value(),
        );
        platform::lv_obj_set_style_bg_opa(self.visual.overlay, opacity, 0);
    }

    /// Leave one complete page on screen before removing the noninteractive proxy.
    pub(super) unsafe fn finish(self) -> bool {
        let returning = self.spring.target() == 0;
        self.show_layer(!returning);
        self.from.set_visible(true);
        self.to.set_visible(true);
        platform::lv_timer_del(self.timer);
        platform::lvx_object_delete(self.visual.overlay);
        returning
    }
}

unsafe fn set_visible(object: *mut c_void, visible: bool) {
    if object.is_null() { return; }
    if visible {
        platform::lv_obj_clear_flag(object, FLAG_HIDDEN);
    } else {
        platform::lvx_object_add_flag(object, FLAG_HIDDEN);
    }
}
