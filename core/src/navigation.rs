//! Chaos-owned navigation within the launcher activity.
use crate::{app, components, homepage, platform};
use crate::page_transition::{PageLayer, PageTransition};
use chaos_ui::FLAG_HIDDEN;
use core::{ffi::c_void, ptr};

#[cfg(any(chaos_application_service, chaos_p65))]
pub(crate) mod retire;
mod touch_back;
#[cfg(chaos_n67_scoped_files)]
mod n67;
#[cfg(chaos_n67_scoped_files)]
pub(crate) use n67::refresh_dot;
pub(crate) use touch_back::pointer_event;

const STACK_CAPACITY: usize = 8;
const SCROLL_CHAIN_HOR: u32 = 1 << 8;
pub(crate) const PRESS_LOCK: u32 = 0x2000;
const GESTURE_BUBBLE: u32 = 0x8000;
const SWIPE_EDGE_WIDTH: i32 = 44;

#[derive(Clone, Copy)]
struct Page {
    layer: PageLayer,
    descriptor: *mut app::FirmwarePageDescriptor,
}

impl Page {
    const EMPTY: Self = Self {
        layer: PageLayer { clip: ptr::null_mut(), canvas: ptr::null_mut() },
        descriptor: ptr::null_mut(),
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
        self.release(false);
    }

    unsafe fn release(self, retiring: bool) {
        if let Some(descriptor) = self.descriptor.as_ref() {
            if let Some(destroy) = descriptor.on_ui_destroy { destroy(self.descriptor.cast()); }
            if !retiring { self.layer.delete(); }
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
static mut PAUSED: bool = false;
#[cfg(not(chaos_lvgl8))]
pub(crate) unsafe fn pointer_page()->u32 { STACK[DEPTH].layer.canvas as u32 }
static mut PENDING: Option<Request> = None;
static mut FOLLOW_UP: Option<Request> = None;
static mut TIMER: *mut c_void = ptr::null_mut();
static mut TRANSITION: Option<PageTransition> = None;

/// Visual work can wait from the first touch, before a back request or a
/// horizontal drag has been recognized. A vertical scroll releases this guard.
#[cfg(not(chaos_lvgl8))]
pub(crate) unsafe fn pending() -> bool {
    matches!(PENDING, Some(_)) || touch_back::recent_input()
}

#[cfg(not(chaos_lvgl8))]
pub(crate) unsafe fn transitioning() -> bool {
    (&*ptr::addr_of!(TRANSITION)).is_some()
}

#[cfg(not(chaos_lvgl8))]
pub(crate) unsafe fn dragging() -> bool {
    touch_back::tracking()
}

static mut SWIPE_EDGE: *mut c_void = ptr::null_mut();
static mut EDGE_PRESS: Option<(i32, i32)> = None;

pub(crate) unsafe fn create(root: *mut c_void) -> *mut c_void {
    if root.is_null() { return root; }
    let Some(layer) = PageLayer::create(root) else { return root; };
    let home = layer.canvas;
    PAUSED = false;
    ROOT = root;
    STACK[0] = Page { layer, ..Page::EMPTY };
    bind_back_gesture(home);
    home
}

pub(crate) unsafe fn open(id: u16) -> bool {
    open_route(id, None)
}

pub(crate) unsafe fn open_module(index: usize) -> bool {
    open_route(crate::core_pages::TOOLS_ID, Some(index))
}

unsafe fn open_route(id: u16, module: Option<usize>) -> bool {
    // Consume shortcuts before consent, including firmware fallback routes.
    if !crate::agreement::accepted() { return true; }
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
    if DEPTH > 0 && !crate::agreement::accepted() { return true; }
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
    TIMER = platform::lv_timer_create(dispatch, crate::core_pages::DISPATCH_MS, ptr::null_mut());
    if !TIMER.is_null() {
        PENDING = Some(request);
        if DEPTH == 0 && matches!(request, Request::Open(..)) {
            capture_gesture(STACK[0].layer.canvas, true);
        }
    }
}

unsafe fn cancel() {
    if DEPTH == 0 && matches!(PENDING, Some(Request::Open(..))) {
        capture_gesture(STACK[0].layer.canvas, false);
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
    if event.is_null() || touch_back::owns_pointer() || crate::cube_pages::dragging_card()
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
    if !crate::agreement::accepted() { return; }
    if matches!(request, Some(Request::Swipe)) {
        back_by_swipe();
        return;
    }
    match request {
        Some(Request::Open(descriptor, module)) => {
            let preparing = PageTransition::preparing();
            let Some(layer) = PageLayer::create(ROOT) else {
                if DEPTH == 0 { capture_gesture(STACK[0].layer.canvas, false); }
                return;
            };
            let surface = layer.canvas;
            let next = Page { layer, descriptor };
            if let Some(index) = module { crate::cube_pages::prepare_opening(index); }
            if let Some(create) = (*descriptor).on_create {
                if create(descriptor.cast(), surface, ptr::null_mut()) != 0 {
                    next.destroy();
                    if DEPTH == 0 { capture_gesture(STACK[0].layer.canvas, false); }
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
            if !start_transition(true, preparing) {
                if DEPTH == 1 { capture_gesture(previous.layer.canvas, false); }
                set_visible(previous.layer.canvas, false);
            }
        }
        Some(Request::Back) if DEPTH > 0 => {
            if !start_transition(false, None) {
                pop(false);
                dispatch_follow_up();
            }
        }
        _ => {},
    }
}

unsafe fn start_transition(forward: bool, preparing: Option<u32>) -> bool {
    let lower = STACK[DEPTH - 1];
    let upper = STACK[DEPTH];
    set_visible(lower.layer.canvas, true);
    set_visible(upper.layer.canvas, true);
    let Some(mut transition) = PageTransition::with_layers(
        lower.layer.behind(upper.layer), forward, None, preparing, animate_transition,
    )
        else { return false; };
    if !forward && matches!(FOLLOW_UP, Some(Request::Back)) { transition.expedite(); }
    if DEPTH == 1 { capture_gesture(STACK[0].layer.canvas, true); }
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
    if timer == transition.timer && transition.advance() {
        finish_transition();
        dispatch_follow_up();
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
    set_visible(STACK[DEPTH].layer.canvas, upper_visible);
    set_visible(STACK[DEPTH - 1].layer.canvas, !upper_visible);
}

unsafe fn pop(hidden: bool) {
    let outgoing = STACK[DEPTH];
    outgoing.pause();
    #[cfg(any(chaos_application_service, chaos_p65))]
    let retiring = hidden && (*outgoing.descriptor).page_id == crate::core_pages::TOOLS_ID
        && crate::cube_pages::retire_hidden_list(outgoing.layer);
    #[cfg(not(any(chaos_application_service, chaos_p65)))]
    let retiring = { let _ = hidden; false };
    // Release Cube timers and input ownership immediately. Only the hidden
    // native controls can outlive this callback.
    outgoing.release(retiring);
    STACK[DEPTH] = Page::EMPTY;
    DEPTH -= 1;
    set_visible(STACK[DEPTH].layer.canvas, true);
    if DEPTH == 0 { homepage::after_pop(); } else { STACK[DEPTH].resume(); }
}

unsafe fn finish_transition() {
    let Some(transition) = (*ptr::addr_of_mut!(TRANSITION)).take() else { return; };
    let forward = transition.going_forward();
    remove_swipe_edge();
    show_layers(forward);
    if forward {
        transition.finish();
    } else {
        transition.finish_removing_outgoing();
    }
    if DEPTH == 1 { capture_gesture(STACK[0].layer.canvas, false); }
    if !forward { pop(true); }
}

// Only reset a live internal stack. The launcher may cache the root after
// Back, so replace the old home and its shortcuts before requesting exit.
pub(crate) unsafe fn check_consent(exit: bool) -> bool {
    if PAUSED || DEPTH == 0 || ROOT.is_null() { return false; }
    if !crate::agreement::required() {
        crate::agreement::refresh_review();
        return false;
    }
    let root = ROOT;
    let home = STACK[0].layer;
    destroy();
    homepage::unmount();
    home.delete();
    homepage::mount(create(root));
    if exit { platform::activity_page_back(); }
    true
}

pub(crate) unsafe fn resume() -> bool {
    PAUSED = false;
    if check_consent(false) { return true; }
    if DEPTH == 0 { return false; }
    STACK[DEPTH].resume();
    true
}

pub(crate) unsafe fn pause() -> bool {
    #[cfg(chaos_n67_scoped_files)]
    n67::clear();
    PAUSED = true;
    touch_back::cancel();
    cancel();
    FOLLOW_UP = None;
    finish_transition();
    #[cfg(any(chaos_application_service, chaos_p65))]
    retire::drain();
    if DEPTH == 0 { return false; }
    STACK[DEPTH].pause();
    true
}

pub(crate) unsafe fn destroy() {
    #[cfg(chaos_n67_scoped_files)]
    n67::clear();
    #[cfg(any(chaos_application_service, chaos_p65))]
    retire::drain();
    touch_back::cancel();
    cancel();
    FOLLOW_UP = None;
    remove_swipe_edge();
    if let Some(transition) = (*ptr::addr_of_mut!(TRANSITION)).take() { transition.finish(); }
    while DEPTH > 0 {
        STACK[DEPTH].destroy();
        STACK[DEPTH] = Page::EMPTY;
        DEPTH -= 1;
    }
    // The launcher destroys the home tree. Retire its extra viewport too.
    crate::motion::forget_tree(STACK[0].layer.clip);
    STACK[0] = Page::EMPTY;
    ROOT = ptr::null_mut();
}
