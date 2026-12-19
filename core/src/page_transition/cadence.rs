// SPDX-License-Identifier: Apache-2.0
//! The timer and LVGL refresh do not share a phase. A short UI turn can
//! sample the spring as soon as LVGL has drawn the previous pose. Otherwise
//! coalesce it until the regular deadline. No UI work in the draw callback.
use crate::platform;
use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, Ordering::Relaxed},
};

pub(super) const POLL_MS: u32 = 8;
pub(super) const DEADLINE_MS: u32 = 15;
const DRAW_MAIN_END: u32 = 25;

// The host stack, Cube interior and module manager can each own a slide.
// The scrim belongs to just one slide. Never keep a pointer into a movable
// PageTransition or attach a listener to the retained page tree.
struct Signal {
    shade: AtomicPtr<c_void>,
    drawn: AtomicBool,
}

static SIGNALS: [Signal; 3] = [const {
    Signal {
        shade: AtomicPtr::new(ptr::null_mut()),
        drawn: AtomicBool::new(false),
    }
}; 3];

unsafe extern "C" fn drew(event: *mut c_void) {
    let shade = platform::motion_event_object(event);
    if shade.is_null() {
        return;
    }
    if let Some(slot) = SIGNALS.iter().find(|s| s.shade.load(Relaxed) == shade) {
        slot.drawn.store(true, Relaxed);
    }
}

pub(super) struct Cadence(Option<&'static Signal>);

impl Cadence {
    pub(super) unsafe fn attach(shade: *mut c_void, clock: Option<u32>) -> Self {
        if clock.is_none() {
            return Self(None);
        }
        // Only the UI owner creates and retires slides.
        let Some(slot) = SIGNALS.iter().find(|s| s.shade.load(Relaxed).is_null()) else {
            return Self(None);
        };
        if !platform::subscribe(
            shade,
            drew as *const () as _,
            DRAW_MAIN_END,
            ptr::null_mut(),
        ) {
            return Self(None);
        }
        slot.drawn.store(false, Relaxed);
        slot.shade.store(shade, Relaxed);
        Self(Some(slot))
    }

    pub(super) fn period(&self) -> u32 {
        if self.0.is_some() {
            POLL_MS
        } else {
            DEADLINE_MS
        }
    }

    pub(super) fn ready(&self, ms: u32) -> bool {
        // A zero-width or fully clipped scrim may never draw. The deadline
        // also covers consecutive identical rounded positions at the tail.
        ms >= DEADLINE_MS || (ms >= POLL_MS && self.0.is_some_and(|s| s.drawn.load(Relaxed)))
    }

    pub(super) fn submitted(&self) {
        if let Some(slot) = self.0 {
            slot.drawn.store(false, Relaxed);
        }
    }
}

impl Drop for Cadence {
    fn drop(&mut self) {
        if let Some(slot) = self.0 {
            slot.shade.store(ptr::null_mut(), Relaxed);
        }
    }
}
