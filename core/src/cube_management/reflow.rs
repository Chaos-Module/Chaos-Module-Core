//! Module list layout tracks, owned by the visible management page.
use crate::platform;
use chaos_ui::{
    motion::{Mode, Preset, Spring, ONE},
    Backend, InfoCard, ALIGN_TOP_LEFT,
};
use core::{ffi::c_void, ptr};

pub(super) struct Track(Spring);

impl Track {
    pub(super) const fn at(value: i32) -> Self {
        Self(Spring::new(value * ONE))
    }

    pub(super) fn value(&self) -> i32 {
        (self.0.value() + ONE / 2) / ONE
    }

    pub(super) fn moving(&self) -> bool {
        self.0.active()
    }

    pub(super) fn to(&mut self, value: i32, preset: Preset, mode: Mode) {
        let target = value * ONE;
        if self.0.target() != target || mode == Mode::Reduced {
            self.0.retarget(target, preset, mode);
        }
    }

    /// Report whether the rendered value changed. Subpixel movement keeps its
    /// velocity for interruption but does not invalidate the display.
    pub(super) fn advance(&mut self, elapsed: u32) -> bool {
        let before = self.value();
        self.0.advance(elapsed);
        if (self.0.value() - self.0.target()).abs() < ONE / 2
            && self.0.velocity().abs() < i64::from(ONE)
        {
            self.0.finish();
        }
        before != self.value()
    }
}

/// The shared pager buttons and spacer follow the cards without rebuilding the
/// native scroll container or shortening its extent in a single frame.
pub(super) struct Item {
    pub(super) object: *mut c_void,
    pub(super) y: Track,
}

impl Item {
    pub(super) const EMPTY: Self = Self::at(ptr::null_mut(), 0);

    pub(super) const fn at(object: *mut c_void, y: i32) -> Self {
        Self { object, y: Track::at(y) }
    }

    pub(super) unsafe fn remove(&mut self) {
        if !self.object.is_null() {
            platform::lvx_object_delete(self.object);
        }
        *self = Self::EMPTY;
    }

    pub(super) unsafe fn advance(&mut self, b: &Backend, x: i32, elapsed: u32) {
        if self.y.advance(elapsed) {
            self.draw(b, x);
        }
    }

    pub(super) unsafe fn draw(&self, b: &Backend, x: i32) {
        if !self.object.is_null() {
            (b.object_align)(self.object, ALIGN_TOP_LEFT, x, self.y.value());
        }
    }
}

pub(super) unsafe fn opacity(card: &InfoCard, value: i32) {
    let value = value.clamp(0, 255) as u8;
    platform::lv_obj_set_style_bg_opa(card.surface, value, 0);
    for label in [card.title, card.value].into_iter().filter(|label| !label.is_null()) {
        platform::text_opacity(label, value);
    }
}
