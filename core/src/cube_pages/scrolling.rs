//! A bounded window of variable-height cards in one native scroll object.
//! Scroll callbacks only schedule work. The UI timer rechecks the active
//! owner and both edges before calling a provider outside event dispatch.
use super::*;

const CAPACITY: usize = 24;
const PREFIX: usize = ROWS - CAPACITY;
const PREFETCH: i32 = ui::SCREEN_H / 2;

#[derive(Clone, Copy)]
struct Item {
    index: u32,
    surface: *mut c_void,
    y: i32,
    height: i32,
    key: u32,
}

#[derive(Clone, Copy)]
pub(super) struct Window {
    status: bool,
    first: u32,
    len: usize,
    top: i32,
    before: u16,
    after: u16,
    pub(super) spacer: *mut c_void,
    correction: Option<i32>,
    hidden_height: i32,
}

// Only the visible page owns these handles. A full render forgets every old
// handle, even if the outgoing page is retained by a navigation transition.
static mut ITEMS: [Option<Item>; CAPACITY] = [None; CAPACITY];
static mut REFILL: Option<Window> = None;
static mut TIMER: *mut c_void = ptr::null_mut();

pub(super) unsafe fn refilling() -> bool {
    matches!(REFILL, Some(_))
}

pub(super) unsafe fn register(owner: u32, before: u32, after: u32, status: bool) -> i32 {
    if !cube_runtime::is_ui_owner() {
        return -13;
    }
    let Some(frame) = (&mut *ptr::addr_of_mut!(RENDER)).as_mut() else {
        return -13;
    };
    if owner != frame.owner || frame.keyboard {
        return -13;
    }
    let Some(list) = frame.list else {
        return -22;
    };
    if before > 65535
        || after > 65535
        || frame.window.is_some()
        || frame.count > PREFIX
        || list.offset > u32::MAX - CAPACITY as u32
    {
        return -22;
    }
    let spacer = if let Some(old) = REFILL {
        if old.status != status { return -22; }
        frame.y = old.top;
        old.spacer
    } else {
        // Reuse the indicator's scroll sample. Keep an independent listener
        // only when the optional overlay table was full at list creation.
        if !crate::scroll_indicator::observes(frame.content) {
            platform::lv_obj_add_event_cb(
                frame.content,
                observe as *const () as *const c_void,
                platform::LIST_INDICATOR_EVENTS.0,
                ptr::null_mut(),
            );
        }
        ITEMS = [None; CAPACITY];
        ptr::null_mut()
    };
    frame.window = Some(Window {
        status,
        first: list.offset,
        len: 0,
        top: frame.y,
        before: before as u16,
        after: after as u16,
        spacer,
        correction: None,
        // After navigating back into a saved window we know its absolute
        // index, but not the wrapped heights of rows outside that window.
        hidden_height: (list.offset as i32)
            .saturating_mul(chaos_ui::info_card_height(1) + 8)
            .max(0),
    });
    0
}

impl Window {
    pub(super) unsafe fn add(
        &mut self,
        content: *mut c_void,
        y: &mut i32,
        title: &[u8],
        value: &[u8],
        action: Option<u16>,
    ) -> u32 {
        let key = Self::hash(u32::from(action.is_some()), &[title, value]);
        self.place(y, key, [action], |button, top| {
            let spec = chaos_ui::InfoCardSpec { title, value, y: top };
            chaos_ui::wrapping_info_card(&components::backend(), content, spec,
                action.map(|_| CLICK[button])).map(|(c, h)| (c.surface, h))
        })
    }

    fn hash(seed: u32, parts: &[&[u8]]) -> u32 {
        parts.iter().flat_map(|s| s.iter()).fold(seed, |h, &byte| {
            h.wrapping_mul(16777619) ^ u32::from(byte)
        })
    }

    pub(super) unsafe fn status_card(
        &mut self, content: *mut c_void, y: &mut i32, labels: [&[u8]; 4],
        flags: u32, ids: [u32; 3],
    ) -> i32 {
        let actions = ids.map(|id| (id != 0).then_some(id as u16));
        let seed = ids.iter().fold(flags, |v, &id| v.rotate_left(7) ^ id);
        let [title, value, left, right] = labels;
        let surface = self.place(y, Self::hash(seed, &labels), actions, |button, top| {
            let [open, a, b] = core::array::from_fn(|i| actions[i].map(|_| CLICK[button+i]));
            let spec = chaos_ui::StatusCard {
                info: chaos_ui::InfoCardSpec { title, value, y: top },
                captions: [left, right],
                active: [flags & 1 != 0, flags & 2 != 0],
                selected: flags & 4 != 0, open, actions: [a, b],
            };
            chaos_ui::status_card(&components::backend(), content, spec)
        });
        if surface == 0 { -12 } else { 0 }
    }

    // Keep a card and its action slots together as the window moves.
    unsafe fn place<const N: usize>(
        &mut self, y: &mut i32, key: u32, actions: [Option<u16>; N],
        draw: impl FnOnce(usize, i32) -> Option<(*mut c_void, i32)>,
    ) -> u32 {
        let capacity = CAPACITY / N;
        if self.status != (N == 3) || self.len >= capacity { return 0; }
        let index = self.first + self.len as u32;
        let slot = index as usize % capacity;
        let button = PREFIX + slot * N;
        self.len += 1;
        for (i, id) in actions.into_iter().enumerate() { ACTIONS[button+i] = id; }
        if let Some(old) = ITEMS[slot].take() {
            if old.index == index && old.key == key {
                self.correction.get_or_insert(*y - old.y);
                if old.y != *y {
                    (components::backend().object_align)(
                        old.surface,
                        chaos_ui::ALIGN_TOP_LEFT,
                        chaos_ui::THEME.card_x,
                        *y,
                    );
                }
                ITEMS[slot] = Some(Item { y: *y, ..old });
                *y += old.height;
                return old.surface as u32;
            }
            platform::lvx_object_delete(old.surface);
        }
        let Some((surface, height)) = draw(button, *y) else { return 0; };
        if surface.is_null() { return 0; }
        let height = height + 8;
        ITEMS[slot] = Some(Item {
            index,
            surface,
            y: *y,
            height,
            key,
        });
        *y += height;
        surface as u32
    }

    fn direction(self, y: i32, bottom: i32) -> Option<u16> {
        if self.before != 0 && y <= self.top + PREFETCH {
            return Some(self.before);
        }
        if self.after != 0 && bottom <= PREFETCH && y > self.top {
            return Some(self.after);
        }
        None
    }
}

/// Use the logical list position instead of rewinding the thumb whenever
/// the first eight cards are recycled. Until EOF reserve one batch of travel.
pub(crate) unsafe fn indicator(object: *mut c_void, y: i32, bottom: i32) -> (i32, i32) {
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    status_rows::scrolled(object, y);
    let Some(window) = (&*ptr::addr_of!(PRESENTED))
        .as_ref()
        .filter(|view| view.content == object)
        .and_then(|view| view.window)
    else {
        return (y, bottom);
    };
    schedule(window, y, bottom);
    let remaining = if window.after != 0 {
        bottom.max(PREFETCH + (CAPACITY as i32 / 3) * (chaos_ui::info_card_height(1) + 8))
    } else {
        bottom
    };
    (y.saturating_add(window.hidden_height), remaining)
}

unsafe extern "C" fn observe(event: *mut c_void) {
    if !VISIBLE || DIRTY || !TIMER.is_null() || refilling() {
        return;
    }
    let Some(view) = (&*ptr::addr_of!(PRESENTED)).as_ref() else {
        return;
    };
    let object = platform::motion_event_object(event);
    if view.content == object {
        if let Some(window) = view.window {
            schedule(window, platform::list_scroll_y(object), platform::list_scroll_bottom(object));
        }
    }
}

unsafe fn schedule(window: Window, y: i32, bottom: i32) {
    if !VISIBLE || DIRTY || !TIMER.is_null() || refilling() || window.direction(y, bottom).is_none() {
        return;
    }
    TIMER = platform::lv_timer_create(refill, 16, ptr::null_mut());
}

pub(super) unsafe fn cancel() {
    let timer = ptr::replace(ptr::addr_of_mut!(TIMER), ptr::null_mut());
    if !timer.is_null() {
        platform::lv_timer_del(timer);
    }
}

unsafe extern "C" fn refill(timer: *mut c_void) {
    if timer.is_null() || timer != TIMER {
        return;
    }
    cancel();
    if !VISIBLE || DIRTY || !cube_runtime::is_ui_owner() {
        return;
    }
    let Some(view) = (&*ptr::addr_of!(PRESENTED)).as_ref() else {
        return;
    };
    let (Some(old), Some(list)) = (view.window, view.list) else {
        return;
    };
    let Some((module, owner)) = SELECTED.and_then(active_pages) else {
        return;
    };
    let (route, content) = (view.route, view.content);
    if route.owner != Some(owner) || route.input || route.page != STACK[DEPTH] {
        return;
    }
    let y = platform::list_scroll_y(content);
    let Some(action) = old.direction(y, platform::list_scroll_bottom(content)) else {
        return;
    };
    if !dispatch_action(module, owner, action, None, false)
        || !DIRTY
        || !matches!(NEXT_PAGE, None)
        || matches!(INPUT_RETURN, Some(_))
    {
        return;
    }
    cancel_repaint();
    REFILL = Some(old);
    RENDER = Some(Render {
        owner,
        #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
        changing_page: false,
        content,
        title: ptr::null_mut(),
        directory: module.directory,
        count: 0,
        content_top: ui::HEADER_H,
        y: old.top,
        keyboard: false,
        composer: ptr::null_mut(),
        list: None,
        list_navigation: None,
        previous_choices: [None; ROWS],
        window: None,
    });
    let api = file_ui(owner, content);
    let result = (module.render)(route.page, ptr::addr_of!(api).cast());
    let frame = (*ptr::addr_of_mut!(RENDER)).take().unwrap();
    // A provider can withdraw the window or report an error. Let the normal
    // page owner render that state, without retaining partial row handles.
    let Some(mut window) = frame
        .window
        .filter(|_| result == 0 && frame.list.is_some_and(|new| list.same_collection(new)))
    else {
        REFILL = None;
        repaint();
        return;
    };
    for i in 0..CAPACITY {
        if let Some(row) = ITEMS[i] {
            if row.index < window.first || row.index >= window.first + window.len as u32 {
                platform::lvx_object_delete(row.surface);
                ITEMS[i] = None;
                let stride = if window.status { 3 } else { 1 };
                for j in 0..stride { ACTIONS[PREFIX + i * stride + j] = None; }
            }
        }
    }
    if !window.spacer.is_null() {
        platform::lvx_object_align(window.spacer, chaos_ui::ALIGN_TOP_LEFT, 0, frame.y);
    }
    if window.first != 0 {
        if let Some(delta) = window.correction {
            window.hidden_height = old.hidden_height.saturating_sub(delta).max(0);
        }
    }
    if let Some(view) = (&mut *ptr::addr_of_mut!(PRESENTED)).as_mut() {
        view.list = frame.list;
        view.window = Some(window);
    }
    // The first shared row stays under the same pixel, including wrapped names.
    let adjustment = window.correction.unwrap_or(0);
    if adjustment != 0 {
        platform::list_scroll_to_y(content, y + adjustment);
    }
    REFILL = None;
    DIRTY = false;
}
