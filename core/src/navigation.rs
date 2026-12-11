//! Chaos-owned navigation within the launcher activity.
use crate::{app, components, homepage, platform};
use chaos_ui::{motion::{Mode, Preset, Spring, ONE}, PageReveal, FLAG_HIDDEN, THEME};
use core::{ffi::c_void, ptr};

const STACK_CAPACITY: usize = 8;
const GESTURE_BUBBLE: u32 = 0x8000;

#[derive(Clone, Copy)]
struct Page {
    viewport: *mut c_void,
    surface: *mut c_void,
    descriptor: *mut app::FirmwarePageDescriptor,
    origin_y: i32,
}

impl Page {
    const EMPTY: Self = Self {
        viewport: ptr::null_mut(), surface: ptr::null_mut(),
        descriptor: ptr::null_mut(), origin_y: 0,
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
            platform::lvx_object_delete(self.viewport);
        }
    }
}

#[derive(Clone, Copy)]
enum Request {
    Open(*mut app::FirmwarePageDescriptor),
    Back,
}

struct Transition {
    timer: *mut c_void,
    scrim: *mut c_void,
    spring: Spring,
    last_ms: Option<u32>,
    upper_visible: bool,
}

// Only the UI owner can schedule a route or update this stack.
static mut ROOT: *mut c_void = ptr::null_mut();
static mut STACK: [Page; STACK_CAPACITY] = [Page::EMPTY; STACK_CAPACITY];
static mut DEPTH: usize = 0;
static mut PENDING: Option<Request> = None;
static mut TIMER: *mut c_void = ptr::null_mut();
static mut TRANSITION: Option<Transition> = None;

pub(crate) unsafe fn create(root: *mut c_void) -> *mut c_void {
    if root.is_null() { return root; }
    let home = chaos_ui::page_surface(&components::backend(), root);
    if home.is_null() { return root; }
    ROOT = root;
    STACK[0] = Page { viewport: home, surface: home, ..Page::EMPTY };
    bind_back_gesture(home);
    home
}

pub(crate) unsafe fn open(id: u16) -> bool {
    if ROOT.is_null() { return false; }
    if let Some(page) = app::internal_page(id) {
        if let Some(transition) = (&*ptr::addr_of!(TRANSITION)).as_ref() {
            if transition.spring.value() < ONE / 2 || transition.spring.target() == 0 { return true; }
        }
        // Page owners are singletons. An already stacked page keeps its state.
        let stack = &*ptr::addr_of!(STACK);
        if DEPTH + 1 < STACK_CAPACITY && stack[..=DEPTH].iter().all(|entry| entry.descriptor != page) {
            enqueue(Request::Open(page));
        }
        true
    } else {
        false
    }
}

pub(crate) unsafe fn back() -> bool {
    if ROOT.is_null() { return false; }
    if matches!(PENDING, Some(Request::Open(_))) {
        cancel();
        return true;
    }
    if let Some(transition) = (&mut *ptr::addr_of_mut!(TRANSITION)).as_mut() {
        if transition.spring.target() == ONE {
            transition.spring.retarget(0, Preset::Navigation, Mode::Full);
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
    if matches!(PENDING, Some(_)) { return; }
    if (&*ptr::addr_of!(TRANSITION)).as_ref().is_some_and(|transition|
        transition.spring.value() < ONE / 2 || transition.spring.target() == 0)
    {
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
    finish_transition();
    match request {
        Some(Request::Open(descriptor)) => {
            let b = components::backend();
            let viewport = chaos_ui::page_surface(&b, ROOT);
            if viewport.is_null() { return; }
            let surface = chaos_ui::page_surface(&b, viewport);
            if surface.is_null() {
                platform::lvx_object_delete(viewport);
                return;
            }
            let origin_y = if (*descriptor).page_id == crate::core_pages::SETTINGS_ID {
                THEME.header_h / 2
            } else {
                THEME.screen_h / 2
            };
            let next = Page { viewport, surface, descriptor, origin_y };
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
            if !start_transition(true) { set_visible(previous.viewport, false); }
        }
        Some(Request::Back) if DEPTH > 0 => {
            if !start_transition(false) { pop(); }
        }
        _ => {},
    }
}

unsafe fn start_transition(forward: bool) -> bool {
    if crate::motion::reduced_motion() { return false; }
    let lower = STACK[DEPTH - 1];
    let scrim = chaos_ui::page_scrim(&components::backend(), lower.surface);
    if scrim.is_null() { return false; }
    let timer = platform::lv_timer_create(animate_transition, 16, ptr::null_mut());
    if timer.is_null() {
        platform::lvx_object_delete(scrim);
        return false;
    }
    let mut spring = Spring::new(if forward { 0 } else { ONE });
    spring.retarget(if forward { ONE } else { 0 }, Preset::Navigation, Mode::Full);
    let mut transition = Transition { timer, scrim, spring,
        last_ms: platform::motion_milliseconds(), upper_visible: !forward };
    if DEPTH == 1 { capture_gesture(STACK[0].surface, true); }
    set_visible(lower.viewport, true);
    set_visible(STACK[DEPTH].viewport, !forward);
    paint(&mut transition);
    TRANSITION = Some(transition);
    true
}

unsafe extern "C" fn animate_transition(timer: *mut c_void) {
    let Some(transition) = (&mut *ptr::addr_of_mut!(TRANSITION)).as_mut() else { return; };
    if timer != transition.timer { return; }
    let now = platform::motion_milliseconds();
    let elapsed = match (now, transition.last_ms) {
        (Some(now), Some(last)) => now.wrapping_sub(last),
        _ => 16,
    };
    transition.last_ms = now;
    let position = transition.spring.advance(elapsed);
    if (position - transition.spring.target()).abs() <= ONE / 64 || crate::motion::reduced_motion() {
        finish_transition();
    } else {
        paint(transition);
    }
}

unsafe fn paint(transition: &mut Transition) {
    let upper = STACK[DEPTH];
    let frame = PageReveal::at(transition.spring.value(), upper.origin_y);
    if frame.foreground_visible != transition.upper_visible {
        set_visible(upper.viewport, frame.foreground_visible);
        transition.upper_visible = frame.foreground_visible;
    }
    frame.draw(&components::backend(), upper.viewport, upper.surface);
    platform::lv_obj_set_style_bg_opa(transition.scrim, frame.opacity, 0);
}

unsafe fn set_visible(surface: *mut c_void, visible: bool) {
    if visible {
        platform::lv_obj_clear_flag(surface, FLAG_HIDDEN);
    } else {
        platform::lvx_object_add_flag(surface, FLAG_HIDDEN);
    }
}

unsafe fn show_layers(upper_visible: bool) {
    set_visible(STACK[DEPTH].viewport, upper_visible);
    set_visible(STACK[DEPTH - 1].viewport, !upper_visible);
}

unsafe fn pop() {
    let outgoing = STACK[DEPTH];
    outgoing.pause();
    outgoing.destroy();
    STACK[DEPTH] = Page::EMPTY;
    DEPTH -= 1;
    set_visible(STACK[DEPTH].viewport, true);
    STACK[DEPTH].resume();
}

unsafe fn finish_transition() {
    let Some(transition) = take_transition() else { return; };
    let target = transition.spring.target();
    let upper = STACK[DEPTH];
    PageReveal::at(ONE, upper.origin_y).draw(&components::backend(), upper.viewport, upper.surface);
    show_layers(target == ONE);
    if DEPTH == 1 { capture_gesture(STACK[0].surface, false); }
    if target == 0 { pop(); }
}

unsafe fn take_transition() -> Option<Transition> {
    let transition = (*ptr::addr_of_mut!(TRANSITION)).take()?;
    platform::lv_timer_del(transition.timer);
    platform::lvx_object_delete(transition.scrim);
    Some(transition)
}

pub(crate) unsafe fn resume() -> bool {
    if DEPTH == 0 { return false; }
    STACK[DEPTH].resume();
    true
}

pub(crate) unsafe fn pause() -> bool {
    cancel();
    finish_transition();
    if DEPTH == 0 { return false; }
    STACK[DEPTH].pause();
    true
}

pub(crate) unsafe fn destroy() {
    cancel();
    take_transition();
    while DEPTH > 0 {
        STACK[DEPTH].destroy();
        STACK[DEPTH] = Page::EMPTY;
        DEPTH -= 1;
    }
    STACK[0] = Page::EMPTY;
    ROOT = ptr::null_mut();
}
