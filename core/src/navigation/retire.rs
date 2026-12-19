// SPDX-License-Identifier: Apache-2.0
//! The popped list is hidden and detached from the live Cube view.
//! Release its heavy card trees in separate UI callbacks. Only one root
//! can be waiting. Pausing or destroying the launcher drains it immediately.
use super::{platform, ptr, PageLayer};
use core::ffi::c_void;

pub(crate) const LIMIT: usize = crate::cube_pages::ROWS / 3;
pub(crate) type Cards = [*mut c_void; LIMIT];

struct Hidden {
    layer: PageLayer,
    cards: Cards,
    timer: *mut c_void,
}

static mut HIDDEN: Option<Hidden> = None;

pub(crate) unsafe fn enqueue(layer: PageLayer, cards: Cards) -> bool {
    if matches!(HIDDEN, Some(_)) || cards[1].is_null() {
        return false;
    }
    let timer = platform::lv_timer_create(step, 16, ptr::null_mut());
    if timer.is_null() {
        return false;
    }
    HIDDEN = Some(Hidden {
        layer,
        cards,
        timer,
    });
    true
}

pub(super) unsafe fn drain() {
    let Some(batch) = (*ptr::addr_of_mut!(HIDDEN)).take() else {
        return;
    };
    platform::lv_timer_del(batch.timer);
    batch.layer.delete();
}

unsafe extern "C" fn step(timer: *mut c_void) {
    let Some(batch) = (&mut *ptr::addr_of_mut!(HIDDEN)).as_mut() else {
        return;
    };
    if timer.is_null() || timer != batch.timer {
        return;
    }
    if super::pending() || crate::cube_pages::transitioning() {
        return;
    }
    // Remove from the bottom up. Clear the handle before native deletion,
    // which can synchronously deliver scroll and delete notifications.
    if let Some(card) = batch.cards.iter_mut().rev().find(|c| !c.is_null()) {
        let object = core::mem::replace(card, ptr::null_mut());
        platform::lvx_object_delete(object);
    } else {
        drain();
    }
}
