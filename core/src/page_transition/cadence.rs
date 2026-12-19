// SPDX-License-Identifier: Apache-2.0
//! The timer and LVGL refresh do not share a phase. A short UI turn can
//! sample the spring as soon as LVGL has drawn the previous pose. Otherwise
//! coalesce it until the regular deadline. No UI work in the draw callback.
use crate::platform;
use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicPtr, AtomicU32, Ordering::Relaxed},
};

pub(super) const POLL_MS: u32 = 8;
pub(super) const DEADLINE_MS: u32 = 15;
const DRAW_MAIN_END: u32 = 25;
const UNSEEN: u32 = u32::MAX;

// The host stack, Cube interior and module manager can each own a slide.
// The scrim belongs to just one slide. Never keep a pointer into a movable
// PageTransition or attach a listener to the retained page tree.
struct Signal {
    shade: AtomicPtr<c_void>,
    drawn_at: AtomicU32,
}

static SIGNALS: [Signal; 3] = [const {
    Signal {
        shade: AtomicPtr::new(ptr::null_mut()),
        drawn_at: AtomicU32::new(UNSEEN),
    }
}; 3];

unsafe extern "C" fn drew(event: *mut c_void) {
    let shade = platform::motion_event_object(event);
    if shade.is_null() {
        return;
    }
    if let Some(slot) = SIGNALS.iter().find(|s| s.shade.load(Relaxed) == shade) {
        // A tiled redraw may issue multiple callbacks for a single pose.
        if slot.drawn_at.load(Relaxed) == UNSEEN {
            if let Some(ms) = platform::motion_milliseconds() {
                slot.drawn_at.store(ms, Relaxed);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Cadence {
    slot: Option<&'static Signal>,
    previous_draw: Option<u32>,
}

impl Cadence {
    pub(super) unsafe fn attach(shade: *mut c_void, clock: Option<u32>) -> Self {
        if clock.is_none() {
            return Self::default();
        }
        // Only the UI owner creates and retires slides.
        let Some(slot) = SIGNALS.iter().find(|s| s.shade.load(Relaxed).is_null()) else {
            return Self::default();
        };
        if !platform::subscribe(
            shade,
            drew as *const () as _,
            DRAW_MAIN_END,
            ptr::null_mut(),
        ) {
            return Self::default();
        }
        slot.drawn_at.store(UNSEEN, Relaxed);
        slot.shade.store(shade, Relaxed);
        Self {
            slot: Some(slot),
            previous_draw: None,
        }
    }

    pub(super) fn period(&self) -> u32 {
        if self.slot.is_some() {
            POLL_MS
        } else {
            DEADLINE_MS
        }
    }

    pub(super) fn ready(&self, ms: u32) -> bool {
        // A zero-width or fully clipped scrim may never draw. The deadline
        // also covers consecutive identical rounded positions at the tail.
        ms >= DEADLINE_MS
            || (ms >= POLL_MS
                && self
                    .slot
                    .is_some_and(|s| s.drawn_at.load(Relaxed) != UNSEEN))
    }

    pub(super) fn record_draw(&mut self) {
        let Some(slot) = self.slot else {
            return;
        };
        let now = slot.drawn_at.load(Relaxed);
        if now == UNSEEN {
            return;
        }
        if let Some(previous) = self.previous_draw.replace(now) {
            super::intervals::record(now.wrapping_sub(previous));
        }
    }

    pub(super) fn released(&mut self) {
        // Never include the time a finger held the gesture stationary.
        self.previous_draw = None;
        self.submitted();
    }

    pub(super) fn submitted(&self) {
        if let Some(slot) = self.slot {
            slot.drawn_at.store(UNSEEN, Relaxed);
        }
    }
}

impl Drop for Cadence {
    fn drop(&mut self) {
        if let Some(slot) = self.slot {
            slot.shade.store(ptr::null_mut(), Relaxed);
        }
    }
}
