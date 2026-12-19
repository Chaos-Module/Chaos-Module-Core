// SPDX-License-Identifier: Apache-2.0
//! Recreate the visible part of a returning status list first. A module may
//! pass stack strings. Only copied data and host action slots survive render.
use super::*;

const CAPACITY: usize = ROWS / 3;
const MARGIN: i32 = ui::SCREEN_H / 2;

struct Row {
    y: i32,
    height: i32,
    slot: usize,
    flags: u32,
    title: [u8; 129],
    value: [u8; 129],
    left: [u8; 33],
    right: [u8; 33],
}

fn copy<const N: usize>(s: &[u8]) -> [u8; N] {
    let mut bytes = [0; N];
    bytes[..s.len()].copy_from_slice(s);
    bytes
}

impl Row {
    unsafe fn mount(&self, content: *mut c_void) -> bool {
        let [open, a, b] = core::array::from_fn(|i| {
            let n = self.slot + i;
            ACTIONS[n].map(|_| CLICK[n])
        });
        let card = chaos_ui::StatusCard {
            info: chaos_ui::InfoCardSpec {
                y: self.y,
                title: &self.title,
                value: &self.value,
            },
            captions: [&self.left, &self.right],
            active: [self.flags & 1 != 0, self.flags & 2 != 0],
            selected: self.flags & 4 != 0,
            open,
            actions: [a, b],
        };
        chaos_ui::status_card(&components::backend(), content, card).is_some_and(|(surface, h)| {
            mounted(content, surface);
            h == self.height
        })
    }
}

// Only outer siblings are tracked. None of their child labels or buttons
// are deleted independently. A new render drops all previous handles.
static mut LIST: *mut c_void = ptr::null_mut();
static mut MOUNTED: [*mut c_void; CAPACITY] = [ptr::null_mut(); CAPACITY];

pub(super) unsafe fn forget_mounted() {
    LIST = ptr::null_mut();
    MOUNTED = [ptr::null_mut(); CAPACITY];
}

pub(super) unsafe fn mounted(content: *mut c_void, card: *mut c_void) {
    if LIST != content {
        forget_mounted();
        LIST = content;
    }
    if let Some(slot) = (&mut *ptr::addr_of_mut!(MOUNTED))
        .iter_mut()
        .find(|p| p.is_null())
    {
        *slot = card;
    }
}

pub(super) unsafe fn retire(
    content: *mut c_void,
    layer: crate::page_transition::PageLayer,
) -> bool {
    !content.is_null() && LIST == content && crate::navigation::retire::enqueue(layer, MOUNTED)
}

static mut ITEMS: [Option<Row>; CAPACITY] = [const { None }; CAPACITY];
static mut ROUTE: Option<Route> = None;
static mut TIMER: *mut c_void = ptr::null_mut();
static mut SCROLL: Option<i32> = None;

pub(super) unsafe fn clear() {
    pause();
    ROUTE = None;
    SCROLL = None;
    for item in &mut *ptr::addr_of_mut!(ITEMS) {
        *item = None;
    }
}

pub(super) unsafe fn pause() {
    let timer = ptr::replace(ptr::addr_of_mut!(TIMER), ptr::null_mut());
    if !timer.is_null() {
        platform::lv_timer_del(timer);
    }
}

pub(super) unsafe fn begin(route: Route, previous: Option<&Presented>) {
    clear();
    forget_mounted();
    if route.owner.is_some()
        && !route.input
        && previous.is_some_and(|p| {
            p.route.owner == route.owner && !p.route.input && p.route.depth > route.depth
        })
    {
        ROUTE = Some(route);
    }
}

fn nearby(top: i32, y: i32, height: i32) -> bool {
    y < top.saturating_add(ui::SCREEN_H + MARGIN) && y + height > top.saturating_sub(MARGIN)
}

pub(super) unsafe fn defer(frame: &Render, flags: u32, labels: [&[u8]; 4]) -> Option<i32> {
    let route = ROUTE?;
    let list = frame.list?;
    if route.owner != Some(frame.owner) {
        return None;
    }
    let top = bookmark_y(route, list).unwrap_or(0).max(0);
    let [title, value, left, right] = labels;
    let h = chaos_ui::status_card_height(title, value)?;
    if nearby(top, frame.y, h) {
        return None;
    }
    let slot = (&mut *ptr::addr_of_mut!(ITEMS))
        .iter_mut()
        .find(|e| e.is_none())?;
    *slot = Some(Row {
        y: frame.y,
        height: h,
        slot: frame.count,
        flags,
        title: copy(title),
        value: copy(value),
        left: copy(left),
        right: copy(right),
    });
    Some(h)
}

unsafe fn content() -> Option<*mut c_void> {
    let route = ROUTE?;
    let view = (&*ptr::addr_of!(PRESENTED)).as_ref()?;
    if !VISIBLE
        || DIRTY
        || view.route != route
        || route.depth != DEPTH
        || STACK[DEPTH] != route.page
        || SELECTED.and_then(active_pages)?.1 != route.owner?
    {
        return None;
    }
    Some(view.content)
}

pub(super) unsafe fn scrolled(object: *mut c_void, y: i32) {
    if matches!(ROUTE, Some(_)) && content() == Some(object) {
        SCROLL = Some(y);
    }
}

unsafe fn pending() -> bool {
    (&*ptr::addr_of!(ITEMS)).iter().any(Option::is_some)
}

pub(super) unsafe fn resume() {
    if !TIMER.is_null() || matches!(ROUTE, None) {
        return;
    }
    if !pending() {
        ROUTE = None;
        return;
    }
    let Some(parent) = content() else {
        return;
    };
    // A changed list can clamp a saved offset to its new end.
    let top = platform::list_scroll_y(parent);
    mount(parent, Some(top), false);
    if DIRTY || !pending() {
        clear();
        return;
    }
    TIMER = platform::lv_timer_create(step, 16, ptr::null_mut());
    if TIMER.is_null() {
        mount(parent, None, true);
        clear();
    }
}

unsafe fn mount(parent: *mut c_void, top: Option<i32>, all: bool) {
    for i in 0..CAPACITY {
        let Some(row) = (&*ptr::addr_of!(ITEMS))[i].as_ref() else {
            continue;
        };
        if top.is_some_and(|y| !nearby(y, row.y, row.height)) {
            continue;
        }
        let row = (*ptr::addr_of_mut!(ITEMS))[i].take().unwrap();
        if !row.mount(parent) {
            // Rebuild synchronously on the next normal owner pass. A repaint
            // of the same page cannot re-enter the return-only fast path.
            DIRTY = true;
            return;
        }
        if top.is_none() && !all {
            break;
        }
    }
}

unsafe extern "C" fn step(timer: *mut c_void) {
    if timer.is_null() || timer != TIMER {
        return;
    }
    let Some(parent) = content() else {
        clear();
        return;
    };
    if let Some(top) = (*ptr::addr_of_mut!(SCROLL)).take() {
        mount(parent, Some(top), false);
    } else if !transitioning() && !crate::navigation::pending() {
        mount(parent, None, false);
    }
    if DIRTY || !pending() {
        clear();
    }
}
