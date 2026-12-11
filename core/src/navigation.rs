//! Chaos-owned navigation within the launcher activity.
use crate::{app, components, homepage, platform};
use crate::page_transition::PageTransition;
use chaos_ui::FLAG_HIDDEN;
use core::{ffi::c_void, ptr};

const STACK_CAPACITY: usize = 8;
const GESTURE_BUBBLE: u32 = 0x8000;

#[derive(Clone, Copy)]
struct Page {
    surface: *mut c_void,
    descriptor: *mut app::FirmwarePageDescriptor,
}

impl Page {
    const EMPTY: Self = Self {
        surface: ptr::null_mut(), descriptor: ptr::null_mut(),
    };

    unsafe fn pause(self) {
        if let Some(descriptor) = self.descriptor.as_ref() {
            if let Some(pause) = descriptor.on_pause { pause(self.descriptor.cast()); }
        } else {
            homepage::pause();
        }
    }

    unsafe fn resume(self) {
        if let Some(descriptor) = self.descriptor.as_ref() {
            if let Some(resume) = descriptor.on_resume { resume(self.descriptor.cast()); }
        } else {
            homepage::resume();
        }
    }

    unsafe fn destroy(self) {
        if let Some(descriptor) = self.descriptor.as_ref() {
            if let Some(destroy) = descriptor.on_ui_destroy { destroy(self.descriptor.cast()); }
            platform::lvx_object_delete(self.surface);
        }
    }
}

#[derive(Clone, Copy)]
enum Request {
    Open(*mut app::FirmwarePageDescriptor),
    Back,
    Swipe,
}

// Only the UI owner can schedule a route or update this stack.
static mut ROOT: *mut c_void = ptr::null_mut();
static mut STACK: [Page; STACK_CAPACITY] = [Page::EMPTY; STACK_CAPACITY];
static mut DEPTH: usize = 0;
static mut PENDING: Option<Request> = None;
static mut FOLLOW_UP: Option<Request> = None;
static mut TIMER: *mut c_void = ptr::null_mut();
static mut TRANSITION: Option<PageTransition> = None;

pub(crate) unsafe fn create(root: *mut c_void) -> *mut c_void {
    if root.is_null() { return root; }
    let home = chaos_ui::page_surface(&components::backend(), root);
    if home.is_null() { return root; }
    ROOT = root;
    STACK[0] = Page { surface: home, ..Page::EMPTY };
    bind_back_gesture(home);
    home
}

pub(crate) unsafe fn open(id: u16) -> bool {
    if ROOT.is_null() { return false; }
    let Some(page) = app::internal_page(id) else { return false; };
    if matches!(PENDING, Some(Request::Back)) && STACK[DEPTH].descriptor == page {
        cancel();
        return true;
    }
    if let Some(transition) = (&mut *ptr::addr_of_mut!(TRANSITION)).as_mut() {
        if STACK[DEPTH].descriptor == page {
            if !transition.going_forward() {
                FOLLOW_UP = None;
                transition.redirect(true);
            }
        } else if (&*ptr::addr_of!(STACK))[..DEPTH].iter().all(|entry| entry.descriptor != page) {
            // The current pair stays on screen until it reaches its target.
            // Retain the latest destination without cutting to a third page.
            FOLLOW_UP = Some(Request::Open(page));
        }
    } else {
        schedule_open(page);
    }
    true
}

unsafe fn schedule_open(page: *mut app::FirmwarePageDescriptor) {
    // Page owners are singletons. An already stacked page keeps its state.
    let stack = &*ptr::addr_of!(STACK);
    if DEPTH + 1 < STACK_CAPACITY && stack[..=DEPTH].iter().all(|entry| entry.descriptor != page) {
        enqueue(Request::Open(page));
    }
}

pub(crate) unsafe fn back() -> bool {
    if ROOT.is_null() { return false; }
    if matches!(PENDING, Some(Request::Open(_))) {
        cancel();
        return true;
    }
    if let Some(transition) = (&mut *ptr::addr_of_mut!(TRANSITION)).as_mut() {
        if transition.going_forward() {
            FOLLOW_UP = None;
            transition.redirect(false);
        } else if DEPTH > 1 {
            FOLLOW_UP = Some(Request::Back);
        } else {
            // Leave the launcher open at the end of an internal return.
            FOLLOW_UP = None;
        }
        return true;
    }
    if DEPTH == 0 { return false; }
    enqueue(Request::Back);
    true
}

// Keep the tree alive until the touch or module callback returns.
unsafe fn enqueue(request: Request) {
    if !TIMER.is_null() { return; }
    TIMER = platform::lv_timer_create(dispatch, 16, ptr::null_mut());
    if !TIMER.is_null() { PENDING = Some(request); }
}

unsafe fn cancel() {
    PENDING = None;
    let timer = ptr::replace(ptr::addr_of_mut!(TIMER), ptr::null_mut());
    if !timer.is_null() { platform::lv_timer_del(timer); }
}

unsafe fn bind_back_gesture(surface: *mut c_void) {
    platform::lv_obj_add_event_cb(
        surface, gesture as *const () as *const c_void, platform::LV_EVENT_GESTURE, ptr::null_mut(),
    );
}

unsafe fn capture_gesture(surface: *mut c_void, capture: bool) {
    if capture {
        platform::lv_obj_clear_flag(surface, GESTURE_BUBBLE);
        platform::lvx_object_add_flag(surface, chaos_ui::FLAG_CLICKABLE);
    } else {
        platform::lv_obj_clear_flag(surface, chaos_ui::FLAG_CLICKABLE);
        platform::lvx_object_add_flag(surface, GESTURE_BUBBLE);
    }
}

unsafe extern "C" fn gesture(event: *mut c_void) {
    if event.is_null() || DEPTH == 0 || !platform::consume_right_gesture(event) {
        return;
    }
    crate::motion::cancel_tap();
    back_by_swipe();
}

pub(crate) unsafe fn defer_swipe() {
    if DEPTH == 0 { return; }
    if matches!(PENDING, Some(Request::Open(_))) {
        cancel();
    } else {
        enqueue(Request::Swipe);
    }
}

unsafe fn back_by_swipe() {
    if DEPTH == 0 { return; }
    if (&*ptr::addr_of!(TRANSITION)).is_some() || matches!(PENDING, Some(_)) {
        back();
        return;
    }
    let id = (*STACK[DEPTH].descriptor).page_id;
    let handled = match id {
        crate::core_pages::TOOLS_ID => crate::cube_pages::back_within_tools(),
        crate::cube_management::PAGE_ID => crate::cube_management::back_within_management(),
        _ => false,
    };
    if !handled { back(); }
}

unsafe extern "C" fn dispatch(timer: *mut c_void) {
    if timer.is_null() || timer != TIMER { return; }
    let request = ptr::replace(ptr::addr_of_mut!(PENDING), None);
    cancel();
    if ROOT.is_null() { return; }
    if matches!(request, Some(Request::Swipe)) {
        back_by_swipe();
        return;
    }
    match request {
        Some(Request::Open(descriptor)) => {
            let surface = chaos_ui::page_surface(&components::backend(), ROOT);
            if surface.is_null() { return; }
            let next = Page { surface, descriptor };
            if let Some(create) = (*descriptor).on_create {
                if create(descriptor.cast(), surface, ptr::null_mut()) != 0 {
                    next.destroy();
                    return;
                }
            }
            let previous = STACK[DEPTH];
            previous.pause();
            DEPTH += 1;
            STACK[DEPTH] = next;
            bind_back_gesture(surface);
            capture_gesture(surface, true);
            next.resume();
            if !start_transition(true) { set_visible(previous.surface, false); }
        }
        Some(Request::Back) if DEPTH > 0 => {
            if !start_transition(false) { pop(); }
        }
        _ => {},
    }
}

unsafe fn start_transition(forward: bool) -> bool {
    let lower = STACK[DEPTH - 1];
    let upper = STACK[DEPTH];
    let Some(transition) = PageTransition::begin(lower.surface, upper.surface, forward, animate_transition)
        else { return false; };
    if DEPTH == 1 { capture_gesture(STACK[0].surface, true); }
    set_visible(lower.surface, true);
    set_visible(STACK[DEPTH].surface, true);
    TRANSITION = Some(transition);
    true
}

unsafe extern "C" fn animate_transition(timer: *mut c_void) {
    let Some(transition) = (&mut *ptr::addr_of_mut!(TRANSITION)).as_mut() else { return; };
    if timer == transition.timer && transition.advance() {
        finish_transition();
        match ptr::replace(ptr::addr_of_mut!(FOLLOW_UP), None) {
            Some(Request::Open(page)) => schedule_open(page),
            Some(Request::Back) => back_by_swipe(),
            _ => {},
        }
    }
}

unsafe fn set_visible(surface: *mut c_void, visible: bool) {
    if visible {
        platform::lv_obj_clear_flag(surface, FLAG_HIDDEN);
    } else {
        platform::lvx_object_add_flag(surface, FLAG_HIDDEN);
    }
}

unsafe fn show_layers(upper_visible: bool) {
    set_visible(STACK[DEPTH].surface, upper_visible);
    set_visible(STACK[DEPTH - 1].surface, !upper_visible);
}

unsafe fn pop() {
    let outgoing = STACK[DEPTH];
    outgoing.pause();
    outgoing.destroy();
    STACK[DEPTH] = Page::EMPTY;
    DEPTH -= 1;
    set_visible(STACK[DEPTH].surface, true);
    STACK[DEPTH].resume();
}

unsafe fn finish_transition() {
    let Some(transition) = (*ptr::addr_of_mut!(TRANSITION)).take() else { return; };
    let forward = transition.going_forward();
    transition.finish();
    show_layers(forward);
    if DEPTH == 1 { capture_gesture(STACK[0].surface, false); }
    if !forward { pop(); }
}

pub(crate) unsafe fn resume() -> bool {
    if DEPTH == 0 { return false; }
    STACK[DEPTH].resume();
    true
}

pub(crate) unsafe fn pause() -> bool {
    cancel();
    FOLLOW_UP = None;
    finish_transition();
    if DEPTH == 0 { return false; }
    STACK[DEPTH].pause();
    true
}

pub(crate) unsafe fn destroy() {
    cancel();
    FOLLOW_UP = None;
    if let Some(transition) = (*ptr::addr_of_mut!(TRANSITION)).take() { transition.finish(); }
    while DEPTH > 0 {
        STACK[DEPTH].destroy();
        STACK[DEPTH] = Page::EMPTY;
        DEPTH -= 1;
    }
    STACK[0] = Page::EMPTY;
    ROOT = ptr::null_mut();
}
