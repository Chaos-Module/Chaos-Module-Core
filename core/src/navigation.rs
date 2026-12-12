//! Chaos-owned navigation within the launcher activity.
use crate::{app, components, homepage, platform};
use crate::page_transition::PageTransition;
use chaos_ui::FLAG_HIDDEN;
use core::{ffi::c_void, ptr};

mod touch_back;
mod header;
pub(crate) use touch_back::pointer_event;

const STACK_CAPACITY: usize = 8;
const SCROLL_CHAIN_HOR: u32 = 1 << 8;
const PRESS_LOCK: u32 = 0x2000;
const GESTURE_BUBBLE: u32 = 0x8000;
const SWIPE_EDGE_WIDTH: i32 = 44;

#[derive(Clone, Copy)]
struct Page {
    surface: *mut c_void,
    descriptor: *mut app::FirmwarePageDescriptor,
    header: *mut c_void,
}

impl Page {
    const EMPTY: Self = Self {
        surface: ptr::null_mut(), descriptor: ptr::null_mut(), header: ptr::null_mut(),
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

    unsafe fn show_header(self, visible: bool) {
        if !self.header.is_null() { set_visible(self.header, visible); }
    }

    unsafe fn destroy(self) {
        if let Some(descriptor) = self.descriptor.as_ref() {
            if let Some(destroy) = descriptor.on_ui_destroy { destroy(self.descriptor.cast()); }
            if !self.header.is_null() { platform::lvx_object_delete(self.header); }
            platform::lvx_object_delete(self.surface);
        }
    }
}

#[derive(Clone, Copy)]
enum Request {
    Open(*mut app::FirmwarePageDescriptor, Option<usize>),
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
static mut SWIPE_EDGE: *mut c_void = ptr::null_mut();
static mut EDGE_PRESS: Option<(i32, i32)> = None;

pub(crate) unsafe fn create(root: *mut c_void) -> *mut c_void {
    if root.is_null() { return root; }
    let home = chaos_ui::page_surface(&components::backend(), root);
    if home.is_null() { return root; }
    ROOT = root;
    STACK[0] = Page { surface: home, ..Page::EMPTY };
    bind_back_gesture(home);
    home
}

/// Headers are siblings of moving surfaces. Only the front route owns the
/// clock, gradient and Back target while the two bodies share the screen.
/// Standalone firmware pages and local subviews keep their own parent.
pub(crate) unsafe fn header_host(surface: *mut c_void, fallback: *mut c_void) -> *mut c_void {
    if ROOT.is_null() || STACK[DEPTH].surface != surface { return fallback; }
    clear_header(surface);
    let b = components::backend();
    let host = chaos_ui::page_scrim(&b, ROOT);
    if host.is_null() { return fallback; }
    (b.object_set_size)(host, chaos_ui::THEME.screen_w, chaos_ui::SCROLLING_HEADER_HEIGHT);
    platform::lv_obj_set_style_bg_opa(host, 0, 0);
    STACK[DEPTH].header = host;
    host
}

/// A tools-list repaint can replace its header without popping the route.
pub(crate) unsafe fn clear_header(surface: *mut c_void) {
    if ROOT.is_null() || STACK[DEPTH].surface != surface { return; }
    header::finish();
    let header = ptr::replace(ptr::addr_of_mut!(STACK[DEPTH].header), ptr::null_mut());
    if !header.is_null() { platform::lvx_object_delete(header); }
}

pub(crate) unsafe fn open(id: u16) -> bool {
    open_route(id, None)
}

pub(crate) unsafe fn open_module(index: usize) -> bool {
    open_route(crate::core_pages::TOOLS_ID, Some(index))
}

unsafe fn open_route(id: u16, module: Option<usize>) -> bool {
    if ROOT.is_null() { return false; }
    let Some(page) = app::internal_page(id) else { return false; };
    touch_back::cancel();
    if matches!(PENDING, Some(Request::Back)) && STACK[DEPTH].descriptor == page {
        cancel();
        FOLLOW_UP = None;
        return true;
    }
    if let Some(transition) = (&mut *ptr::addr_of_mut!(TRANSITION)).as_mut() {
        if STACK[DEPTH].descriptor == page {
            if !transition.going_forward() {
                FOLLOW_UP = None;
                transition.redirect_quickly(true);
            }
        } else if (&*ptr::addr_of!(STACK))[..DEPTH].iter().all(|entry| entry.descriptor != page) {
            // The current pair stays on screen until it reaches its target.
            // Retain the latest destination without cutting to a third page.
            FOLLOW_UP = Some(Request::Open(page, module));
            if !transition.going_forward() { transition.expedite(); }
        }
    } else {
        schedule_open(page, module);
    }
    true
}

unsafe fn schedule_open(page: *mut app::FirmwarePageDescriptor, module: Option<usize>) {
    // Page owners are singletons. An already stacked page keeps its state.
    let stack = &*ptr::addr_of!(STACK);
    if DEPTH + 1 < STACK_CAPACITY && stack[..=DEPTH].iter().all(|entry| entry.descriptor != page) {
        enqueue(Request::Open(page, module));
    }
}

pub(crate) unsafe fn back() -> bool {
    if ROOT.is_null() { return false; }
    if matches!(PENDING, Some(Request::Open(..))) {
        cancel();
        return true;
    }
    if matches!(PENDING, Some(Request::Back)) {
        if DEPTH > 1 { FOLLOW_UP = Some(Request::Back); }
        return true;
    }
    if let Some(transition) = (&mut *ptr::addr_of_mut!(TRANSITION)).as_mut() {
        if transition.going_forward() {
            FOLLOW_UP = None;
            transition.redirect_quickly(false);
        } else if DEPTH > 1 {
            FOLLOW_UP = Some(Request::Back);
            transition.expedite();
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
    if !TIMER.is_null() {
        PENDING = Some(request);
        if DEPTH == 0 && matches!(request, Request::Open(..)) {
            capture_gesture(STACK[0].surface, true);
        }
    }
}

unsafe fn cancel() {
    if DEPTH == 0 && matches!(PENDING, Some(Request::Open(..))) {
        capture_gesture(STACK[0].surface, false);
    }
    PENDING = None;
    let timer = ptr::replace(ptr::addr_of_mut!(TIMER), ptr::null_mut());
    if !timer.is_null() { platform::lv_timer_del(timer); }
}

unsafe fn bind_back_gesture(surface: *mut c_void) {
    platform::lv_obj_add_event_cb(
        surface, gesture as *const () as *const c_void, platform::LV_EVENT_GESTURE, ptr::null_mut(),
    );
    for code in [1, 2, 3, 8] {
        platform::lv_obj_add_event_cb(surface, observe_pointer as *const () as *const c_void,
            code, ptr::null_mut());
    }
}

unsafe extern "C" fn observe_pointer(event: *mut c_void) { pointer_event(event); }

unsafe fn capture_gesture(surface: *mut c_void, capture: bool) {
    if capture {
        platform::lv_obj_clear_flag(surface, GESTURE_BUBBLE | SCROLL_CHAIN_HOR);
        platform::lvx_object_add_flag(surface, chaos_ui::FLAG_CLICKABLE);
    } else {
        platform::lv_obj_clear_flag(surface, chaos_ui::FLAG_CLICKABLE);
        platform::lvx_object_add_flag(surface, GESTURE_BUBBLE | SCROLL_CHAIN_HOR);
    }
}

unsafe extern "C" fn gesture(event: *mut c_void) {
    if event.is_null() || touch_back::owns_pointer()
        || (DEPTH == 0 && !matches!(PENDING, Some(Request::Open(..))))
        || !platform::consume_right_gesture(event)
    {
        return;
    }
    crate::motion::cancel_tap();
    back_by_swipe();
}

pub(crate) unsafe fn defer_swipe() {
    touch_back::cancel();
    if matches!(PENDING, Some(Request::Open(..))) {
        cancel();
    } else if DEPTH > 0 {
        enqueue(Request::Swipe);
    }
}

unsafe fn back_by_swipe() {
    if (&*ptr::addr_of!(TRANSITION)).is_some() || matches!(PENDING, Some(_)) {
        back();
        return;
    }
    if DEPTH == 0 { return; }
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
        Some(Request::Open(descriptor, module)) => {
            let surface = chaos_ui::page_surface(&components::backend(), ROOT);
            if surface.is_null() {
                if DEPTH == 0 { capture_gesture(STACK[0].surface, false); }
                return;
            }
            let next = Page { surface, descriptor, ..Page::EMPTY };
            if let Some(index) = module { crate::cube_pages::prepare_opening(index); }
            if let Some(create) = (*descriptor).on_create {
                if create(descriptor.cast(), surface, ptr::null_mut()) != 0 {
                    next.destroy();
                    if DEPTH == 0 { capture_gesture(STACK[0].surface, false); }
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
            if !start_transition(true) {
                if DEPTH == 1 { capture_gesture(previous.surface, false); }
                previous.show_header(false);
                set_visible(previous.surface, false);
            }
        }
        Some(Request::Back) if DEPTH > 0 => {
            if !start_transition(false) {
                pop();
                dispatch_follow_up();
            }
        }
        _ => {},
    }
}

unsafe fn start_transition(forward: bool) -> bool {
    let lower = STACK[DEPTH - 1];
    let upper = STACK[DEPTH];
    // A route with its own moving header covers the old one as it enters.
    // For pinned routes keep one live Back target and blend only the artwork.
    lower.show_header(upper.header.is_null());
    upper.show_header(true);
    set_visible(lower.surface, true);
    set_visible(upper.surface, true);
    let Some(mut transition) = PageTransition::begin(lower.surface, upper.surface, forward, animate_transition)
        else { return false; };
    if !forward && matches!(FOLLOW_UP, Some(Request::Back)) { transition.expedite(); }
    if DEPTH == 1 { capture_gesture(STACK[0].surface, true); }
    header::begin(lower, upper, transition.spring().value());
    TRANSITION = Some(transition);
    install_swipe_edge();
    true
}

/// During a push/pop, the ordinary hit targets move under the pointer. Keep
/// the left edge stationary so a new gesture has one owner until release.
unsafe fn install_swipe_edge() {
    let b = components::backend();
    let edge = (b.object_create)(ROOT);
    if edge.is_null() { return; }
    let theme = &chaos_ui::THEME;
    (b.object_flatten)(edge);
    platform::lv_obj_set_style_bg_opa(edge, 0, 0);
    (b.object_set_size)(edge, SWIPE_EDGE_WIDTH, theme.screen_h - theme.header_h);
    (b.object_align)(edge, chaos_ui::ALIGN_TOP_LEFT, 0, theme.header_h);
    (b.object_clear_flag)(edge, platform::LV_OBJ_FLAG_SCROLLABLE | GESTURE_BUBBLE | SCROLL_CHAIN_HOR);
    (b.object_add_flag)(edge, platform::LV_OBJ_FLAG_CLICKABLE | PRESS_LOCK);
    for code in [1, 2, 3, 8, platform::LV_EVENT_GESTURE] {
        platform::lv_obj_add_event_cb(edge, swipe_edge as *const () as *const c_void, code, ptr::null_mut());
    }
    SWIPE_EDGE = edge;
}

unsafe extern "C" fn swipe_edge(event: *mut c_void) {
    if touch_back::pointer_event(event) || touch_back::owns_pointer() { return; }
    match platform::lv_event_get_code(event) {
        1 => EDGE_PRESS = platform::touch_point(event),
        3 => EDGE_PRESS = None,
        code => {
            let Some((start_x, start_y)) = EDGE_PRESS else { return; };
            let right = if code == platform::LV_EVENT_GESTURE {
                platform::consume_right_gesture(event)
            } else if let Some((x, y)) = platform::touch_point(event) {
                let dx = x - start_x;
                dx >= 48 && dx > 2 * (y - start_y).abs()
            } else { false };
            if right || code == 8 { EDGE_PRESS = None; }
            if right {
                crate::motion::cancel_tap();
                back_by_swipe();
            }
        }
    }
}

unsafe fn remove_swipe_edge() {
    EDGE_PRESS = None;
    let edge = ptr::replace(ptr::addr_of_mut!(SWIPE_EDGE), ptr::null_mut());
    if !edge.is_null() { platform::lvx_object_delete(edge); }
}

unsafe extern "C" fn animate_transition(timer: *mut c_void) {
    if touch_back::tracking() { return; }
    let Some(transition) = (&mut *ptr::addr_of_mut!(TRANSITION)).as_mut() else { return; };
    if timer != transition.timer { return; }
    if transition.advance() {
        finish_transition();
        dispatch_follow_up();
    } else {
        header::paint(transition.spring().value());
    }
}

unsafe fn dispatch_follow_up() {
    match ptr::replace(ptr::addr_of_mut!(FOLLOW_UP), None) {
        Some(Request::Open(page, module)) => schedule_open(page, module),
        Some(Request::Back) => back_by_swipe(),
        _ => {},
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
    STACK[DEPTH].show_header(upper_visible);
    STACK[DEPTH - 1].show_header(!upper_visible);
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
    STACK[DEPTH].show_header(true);
    STACK[DEPTH].resume();
}

unsafe fn finish_transition() {
    let Some(transition) = (*ptr::addr_of_mut!(TRANSITION)).take() else { return; };
    let forward = transition.going_forward();
    remove_swipe_edge();
    header::finish();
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
    touch_back::cancel();
    cancel();
    FOLLOW_UP = None;
    finish_transition();
    if DEPTH == 0 { return false; }
    STACK[DEPTH].pause();
    true
}

pub(crate) unsafe fn destroy() {
    touch_back::cancel();
    cancel();
    FOLLOW_UP = None;
    remove_swipe_edge();
    header::finish();
    if let Some(transition) = (*ptr::addr_of_mut!(TRANSITION)).take() { transition.finish(); }
    while DEPTH > 0 {
        STACK[DEPTH].destroy();
        STACK[DEPTH] = Page::EMPTY;
        DEPTH -= 1;
    }
    STACK[0] = Page::EMPTY;
    ROOT = ptr::null_mut();
}
