//! Chaos-owned navigation within the launcher activity.
use crate::{app, components, homepage, platform};
use chaos_ui::FLAG_HIDDEN;
use core::{ffi::c_void, ptr};

const STACK_CAPACITY: usize = 8;

#[derive(Clone, Copy)]
struct Page {
    surface: *mut c_void,
    descriptor: *mut app::FirmwarePageDescriptor,
}

impl Page {
    const EMPTY: Self = Self { surface: ptr::null_mut(), descriptor: ptr::null_mut() };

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
}

// Only the UI owner can schedule a route or update this stack.
static mut ROOT: *mut c_void = ptr::null_mut();
static mut STACK: [Page; STACK_CAPACITY] = [Page::EMPTY; STACK_CAPACITY];
static mut DEPTH: usize = 0;
static mut PENDING: Option<Request> = None;
static mut TIMER: *mut c_void = ptr::null_mut();
static mut SCRIM: *mut c_void = ptr::null_mut();

pub(crate) unsafe fn create(root: *mut c_void) -> *mut c_void {
    if root.is_null() { return root; }
    let home = chaos_ui::page_surface(&components::backend(), root);
    if home.is_null() { return root; }
    ROOT = root;
    STACK[0] = Page { surface: home, descriptor: ptr::null_mut() };
    home
}

pub(crate) unsafe fn open(id: u16) -> bool {
    if ROOT.is_null() { return false; }
    if let Some(page) = app::internal_page(id) {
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
    const GESTURE_BUBBLE: u32 = 0x8000;
    platform::lv_obj_clear_flag(surface, GESTURE_BUBBLE);
    platform::lvx_object_add_flag(surface, chaos_ui::FLAG_CLICKABLE);
    platform::lv_obj_add_event_cb(
        surface, gesture as *const () as *const c_void, platform::LV_EVENT_GESTURE, ptr::null_mut(),
    );
}

unsafe extern "C" fn gesture(event: *mut c_void) {
    if event.is_null() || DEPTH == 0 || !matches!(PENDING, None)
        || !platform::consume_right_gesture(event)
    {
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
    clear_scrim();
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
            platform::lvx_object_add_flag(previous.surface, FLAG_HIDDEN);
            DEPTH += 1;
            STACK[DEPTH] = next;
            bind_back_gesture(surface);
        }
        Some(Request::Back) if DEPTH > 0 => {
            let outgoing = STACK[DEPTH];
            outgoing.pause();
            outgoing.destroy();
            STACK[DEPTH] = Page::EMPTY;
            DEPTH -= 1;
            platform::lv_obj_clear_flag(STACK[DEPTH].surface, FLAG_HIDDEN);
        }
        _ => return,
    }
    let page = STACK[DEPTH];
    page.resume();
    SCRIM = components::reveal_content(page.surface);
}

unsafe fn clear_scrim() {
    let scrim = ptr::replace(ptr::addr_of_mut!(SCRIM), ptr::null_mut());
    if !scrim.is_null() { platform::lvx_object_delete(scrim); }
}

pub(crate) unsafe fn resume() -> bool {
    if DEPTH == 0 { return false; }
    STACK[DEPTH].resume();
    true
}

pub(crate) unsafe fn pause() -> bool {
    cancel();
    if DEPTH == 0 { return false; }
    STACK[DEPTH].pause();
    true
}

pub(crate) unsafe fn destroy() {
    cancel();
    clear_scrim();
    while DEPTH > 0 {
        STACK[DEPTH].destroy();
        STACK[DEPTH] = Page::EMPTY;
        DEPTH -= 1;
    }
    STACK[0] = Page::EMPTY;
    ROOT = ptr::null_mut();
}
