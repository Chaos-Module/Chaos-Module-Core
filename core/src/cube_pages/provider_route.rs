// SPDX-License-Identifier: Apache-2.0
//! A transient owner can be requested from a native screen or from another
//! tool. Hold just the latter's page coordinates, never a callback or permit.
use super::*;

#[derive(Clone, Copy, PartialEq)]
struct Request {
    index: usize,
    owner: u32,
    page: u32,
}
impl Request {
    unsafe fn current(self) -> bool {
        VISIBLE
            && !ROOT.is_null()
            && SELECTED == Some(self.index)
            && DEPTH == 0
            && STACK[0] == self.page
            && active_pages(self.index).is_some_and(|(_, o)| o == self.owner)
    }
}
static mut PENDING: Option<(Request, u8)> = None;
static mut RETURN: Option<(Request, InputReturn)> = None;
static mut CLOSING: Option<Request> = None;

pub(crate) unsafe fn open(index: usize, owner: u32, page: u32) -> bool {
    if !active_pages(index).is_some_and(|(p, o)| o == owner && page < p.count)
        || !cube_runtime::is_ui_owner()
        || !crate::app::registered()
        || matches!(PENDING, Some(_))
        || matches!(CLOSING, Some(_))
        || matches!(RETURN, Some(_))
        || matches!(INPUT_RETURN, Some(_))
        || matches!(OPENING, Some(_))
        || matches!(ENTRY_PAGE, Some(_))
    {
        return false;
    }
    let request = Request { index, owner, page };
    if VISIBLE && !ROOT.is_null() {
        // Tools is a singleton. Reopening a stacked activity silently does
        // nothing on .043. Route inside its current foreground surface.
        if editor::active() || keyboard_motion::closing() || matches!(CONFIRMATION, Some(_)) {
            return false;
        }
        cards::cancel_masked();
        RETURN = Some((
            request,
            InputReturn {
                selected: SELECTED,
                stack: STACK,
                depth: DEPTH,
            },
        ));
        DELETE_PERMIT = None;
        DEPTH = 0;
        STACK[0] = page;
        SELECTED = Some(index);
        DIRTY = true;
        PENDING = Some((request, 20));
        schedule_repaint();
    } else {
        PENDING = Some((request, 20));
        open_app_icon(index, page);
    }
    true
}

pub(super) unsafe fn rendered() {
    if PENDING.is_some_and(|(req, _)| req.current()) {
        PENDING = None;
    }
}

pub(super) unsafe fn restore() -> bool {
    if !(&*ptr::addr_of!(RETURN))
        .as_ref()
        .is_some_and(|(req, _)| req.current())
    {
        return false;
    }
    let Some((_, saved)) = ptr::replace(ptr::addr_of_mut!(RETURN), None) else {
        return false;
    };
    SELECTED = saved.selected.filter(|&i| active_pages(i).is_some());
    DEPTH = saved.depth;
    STACK = saved.stack;
    DIRTY = true;
    schedule_repaint();
    true
}

pub(super) unsafe fn close() -> bool {
    if restore() {
        return true;
    }
    let Some(index) = SELECTED else {
        return false;
    };
    if !FROM_MANAGER || DEPTH != 0 || Some(index) != crate::cube_intake::extension_slot() {
        return false;
    }
    let Some((_, owner)) = active_pages(index) else {
        return false;
    };
    // A back action during the stock on_resume callback may be discarded.
    // Wait for the next UI dispatch and check the page is still ours.
    CLOSING = Some(Request {
        index,
        owner,
        page: STACK[0],
    });
    true
}

pub(crate) unsafe fn tick() -> bool {
    if let Some(req) = ptr::replace(ptr::addr_of_mut!(CLOSING), None) {
        if req.current() {
            crate::core_pages::back();
        }
    }
    if let Some((req, ticks)) = PENDING {
        if ticks > 1 {
            PENDING = Some((req, ticks - 1));
        } else {
            abandon(req.owner);
            return false;
        }
    }
    true
}

pub(crate) unsafe fn abandon(owner: u32) {
    if let Some((req, _)) = PENDING.filter(|(req, _)| req.owner == owner) {
        if ENTRY_PAGE == Some((req.index, req.page)) {
            ENTRY_PAGE = None;
            if OPENING == Some(req.index) {
                OPENING = None;
            }
        }
        PENDING = None;
    }
    if CLOSING.is_some_and(|req| req.owner == owner) {
        CLOSING = None;
    }
    if (&*ptr::addr_of!(RETURN))
        .as_ref()
        .is_some_and(|(req, _)| req.owner == owner)
    {
        restore();
        RETURN = None;
    }
}
pub(super) unsafe fn destroy() {
    RETURN = None;
    CLOSING = None;
}
