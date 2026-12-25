//! Native application descriptors, native transitions and image lifetime.
//! Firmware facts and validation scope are recorded in abi/transitions.md.
mod foreground;
mod frame;
use super::p67_memory as memory;
pub(crate) use frame::frame_fence;
pub(crate) use frame::frame_idle;
#[cfg_attr(chaos_p67_v4, path = "p67_transitions/navigation_v4.rs")]
mod navigation;
mod recipe;
use crate::generated_symbols::SYMBOLS as S;
use crate::transition_runtime::{Backend, Runtime, Surface};
use core::{
    ffi::c_void,
    mem::transmute,
    ptr,
    sync::atomic::{AtomicU32, Ordering},
};
#[cfg(any(chaos_application_service, chaos_p65))]
pub(crate) use foreground::activity_instance;
#[cfg(not(chaos_p65))]
pub(crate) use foreground::cursor_page;
pub(crate) use foreground::foreground_resource_root;
pub(crate) use foreground::top_id;
use foreground::{page_view, top_page};
use memory::{half, put, ram, readable, word};
use navigation::{record, CREATE, DESTROY, FOREGROUND, HIDE, OFFSETS, PAGE_BYTES};
#[cfg(chaos_p65)]
const CHILD_COUNT: usize = S.lv_obj_get_child_count;
#[cfg(chaos_p65)]
const CHILD_AT: usize = S.lv_obj_get_child;
#[cfg(not(chaos_p65))]
const CHILD_COUNT: usize = S.child_count;
#[cfg(not(chaos_p65))]
const CHILD_AT: usize = S.child_at;
pub type Handler = unsafe extern "C" fn(u32, u32, u32) -> u32;
static mut OWNER: u32 = 0;
#[cfg(any(chaos_application_service, chaos_p65))]
static mut OBSERVING: bool = false;
#[cfg(any(chaos_application_service, chaos_p65))]
pub(crate) unsafe fn current_ids() -> u32 {
    let page = top_page();
    if page == 0 { 0 } else { word(page, 0x14) }
}
#[cfg(any(chaos_application_service, chaos_p65))]
pub(crate) unsafe fn observe_routes(enable: bool) -> i32 {
    if enable {
        let rc = navigation::observe();
        if rc != 0 { return rc; }
    } else if OBSERVING && OWNER == 0 {
        navigation::disable();
    }
    OBSERVING = enable;
    0
}
static mut HANDLER: Option<Handler> = None;
static mut TIMER: *mut c_void = ptr::null_mut();
static mut RUNTIME: Runtime = Runtime::new();
static mut BUSY: bool = false;
static mut CONTEXT: Option<(u32, recipe::Scalars)> = None;
static mut SHOW_CONTEXT: recipe::Context = [0; recipe::WORDS];
static mut INPUT: recipe::Arguments = [0; recipe::ARGS];
static mut OUTPUT: recipe::Arguments = [0; recipe::ARGS];
// Events write only atomics, including when a native API dispatches synchronously.
static OBJECTS: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];
static EVENTS: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];
unsafe fn root(id: u32) -> u32 {
    let app = record(id);
    if app == 0 {
        return 0;
    }
    let proxy = word(app, 4);
    if proxy & 3 != 0 || !ram(proxy, 0x3a) {
        return 0;
    }
    let root = word(proxy, 0x2c);
    if root & 3 == 0 && ram(root, 0x34) {
        root
    } else {
        0
    }
}
unsafe fn child(parent: u32, object: u32) -> bool {
    if parent & 3 != 0 || !ram(parent, 0x34) || object == 0 {
        return false;
    }
    let count: unsafe extern "C" fn(u32) -> i32 = transmute(CHILD_COUNT);
    let get: unsafe extern "C" fn(u32, u32) -> u32 = transmute(CHILD_AT);
    let n = count(parent);
    if !(0..=128).contains(&n) {
        return false;
    }
    (0..n as u32).any(|i| get(parent, i) == object)
}
unsafe fn front(id: u32) -> bool {
    if top_id() == id {
        return true;
    }
    let page = top_page();
    let app_root = root(id);
    if page == 0 || app_root == 0 {
        return false;
    }
    let page_root = page_view(page);
    page_root == app_root || child(page_root, app_root)
}
fn signal(object: u32) -> Option<usize> {
    (0..8).find(|&i| OBJECTS[i].load(Ordering::Acquire) == object && object != 0)
}
unsafe extern "C" fn event(e: *mut c_void) {
    if e.is_null() {
        return;
    }
    let object = e.cast::<u32>().read();
    if let Some(i) = signal(object) {
        match crate::platform::lv_event_get_code(e) {
            25 => {
                EVENTS[i].fetch_or(1, Ordering::Release);
            }
            36 => {
                EVENTS[i].fetch_or(4, Ordering::Release);
            }
            _ => {}
        }
    }
}
unsafe extern "C" fn completed(animation: u32) {
    if animation & 3 == 0 && ram(animation, 4) {
        if let Some(i) = signal(word(animation, 0)) {
            EVENTS[i].fetch_or(2, Ordering::Release);
        }
    }
}
unsafe fn duration(id: u32, event: u32) -> u32 {
    HANDLER.map_or(0, |h| {
        h(
            id,
            event,
            crate::platform::motion_milliseconds().unwrap_or(0),
        )
    })
}
unsafe fn with_runtime(f: impl FnOnce(&mut Runtime, &mut Native)) {
    if BUSY {
        return;
    }
    BUSY = true;
    f(&mut *ptr::addr_of_mut!(RUNTIME), &mut Native);
    BUSY = false;
}
unsafe fn patch(app: u32, restore: bool) -> bool {
    let entries = [
        (OFFSETS[0], CREATE, on_create as *const () as u32),
        (OFFSETS[1], FOREGROUND, on_foreground as *const () as u32),
        (OFFSETS[2], HIDE, on_hide as *const () as u32),
        (OFFSETS[3], DESTROY, on_destroy as *const () as u32),
    ];
    // Do not partially attach to a page managed by another provider.
    if !restore
        && entries.iter().any(|&(offset, stock, wrapper)| {
            let current = word(app, offset);
            current != stock && current != wrapper
        })
    {
        return false;
    }
    for (offset, stock, wrapper) in entries {
        // Never save wrapper pointers as originals. Only the exact verified
        // stock callback may be replaced, even after native app destruction.
        let (from, to) = if restore {
            (wrapper, stock)
        } else {
            (stock, wrapper)
        };
        if word(app, offset) == from {
            put(app, offset, to);
        }
    }
    true
}
unsafe fn queue_front(id: u32) {
    if let Some((owner, values)) = CONTEXT {
        if !BUSY && id == owner && duration(id, 1) != 0 {
            with_runtime(|runtime, _| runtime.queue(id, values));
        }
    }
}
unsafe extern "C" fn on_create(app: u32, parent: u32, data: u32) -> u32 {
    let id = half(app, 0x16);
    let stock: unsafe extern "C" fn(u32, u32, u32) -> u32 = transmute(CREATE as usize);
    let result = stock(app, parent, data);
    queue_front(id);
    result
}
unsafe extern "C" fn on_foreground(app: u32) {
    let id = half(app, 0x16);
    let stock: unsafe extern "C" fn(u32) = transmute(FOREGROUND as usize);
    stock(app);
    queue_front(id);
}
unsafe fn before_close(app: u32) {
    if BUSY || app & 3 != 0 || !ram(app, PAGE_BYTES) {
        return;
    }
    let id = half(app, 0x16);
    let proxy = word(app, 4);
    if proxy & 3 != 0 || !ram(proxy, 0x3a) || ((proxy + 0x39) as *const u8).read_volatile() == 0 {
        return;
    }
    let Some((owner, values)) = CONTEXT else {
        return;
    };
    if id != owner || record(id) != app || duration(id, 2) == 0 {
        return;
    }
    let close = recipe::exit(values);
    with_runtime(|runtime, b| runtime.before_close(b, id, close));
}
unsafe extern "C" fn on_hide(app: u32) {
    before_close(app);
    let stock: unsafe extern "C" fn(u32) = transmute(HIDE as usize);
    stock(app);
    with_runtime(|runtime, b| runtime.after_close(b));
}
unsafe extern "C" fn on_destroy(app: u32) {
    before_close(app);
    let stock: unsafe extern "C" fn(u32) = transmute(DESTROY as usize);
    stock(app);
    // The descriptor stays in the registry. Do not discard the wrapper's
    // mapping here. Each wrapper always calls its verified native original.
    with_runtime(|runtime, b| runtime.after_close(b));
}
unsafe fn try_open(id: u32, arg: u32, input: u32, output: u32) -> bool {
    if BUSY || OWNER == 0 || !(256..0xffff).contains(&id) {
        return false;
    }
    let app = record(id);
    if app == 0 {
        return false;
    }
    let request = if navigation::desktop() {
        recipe::request(arg, input, output)
    } else {
        None
    };
    // On v4, deep links and non-desktop launch modes keep their own
    // lifecycle. A prior accepted desktop request still needs delivery.
    if (request.is_some() || !cfg!(chaos_p67_v4)) && !patch(app, false) {
        return false;
    }
    CONTEXT = request.map(|values| (id, values));
    if let Some(values) = request {
        if duration(id, 1) != 0 {
            let mut accepted = false;
            with_runtime(|runtime, b| accepted = runtime.open(b, id, values));
            if accepted {
                return true;
            }
        }
    }
    with_runtime(|runtime, b| {
        runtime.cancel_open(b, true);
        runtime.cancel_close(b);
    });
    false
}

#[cfg(not(chaos_p67_v4))]
unsafe extern "C" fn on_show(id: u32, arg: u32, input: u32, output: u32) -> u32 {
    #[cfg(any(chaos_application_service, chaos_p65))]
    if OBSERVING && super::p67_apps::access::intercept(id) {
        return 0;
    }
    if try_open(id, arg, input, output) {
        0
    } else {
        navigation::show(id, arg, input, output)
    }
}
#[cfg(chaos_p67_v4)]
unsafe extern "C" fn on_show(id: u16, arg: u32, input: u32, output: u32) {
    if !try_open(id as u32, arg, input, output) {
        navigation::show(id, arg, input, output);
    }
}
unsafe extern "C" fn tick(_timer: *mut c_void) {
    with_runtime(|runtime, b| runtime.tick(b));
}

unsafe fn timer() -> bool {
    if TIMER.is_null() {
        TIMER = crate::platform::lv_timer_create(tick, 20, ptr::null_mut());
    }
    !TIMER.is_null()
}

#[inline(never)]
pub unsafe fn configure(owner: u32, handler: Option<Handler>) -> i32 {
    if owner == 0 {
        return -22;
    }
    if BUSY || OWNER != 0 && OWNER != owner {
        return -16;
    }
    if handler.is_none() {
        if OWNER == 0 {
            return 0;
        }
        with_runtime(|runtime, b| runtime.stop(b));
        HANDLER = None;
        OWNER = 0;
        CONTEXT = None;
        #[cfg(any(chaos_application_service, chaos_p65))]
        if OBSERVING {
            navigation::restore_pages();
        } else {
            navigation::disable();
        }
        #[cfg(not(any(chaos_application_service, chaos_p65)))]
        navigation::disable();
        // Keep the single maintenance timer alive to retire in-flight native
        // animations. It holds Core callbacks only, never the stopped Cube.
        return 0;
    }
    let status = navigation::enable();
    if status != 0 {
        return status;
    }
    HANDLER = handler;
    OWNER = owner;
    0
}

struct Native;
impl Backend for Native {
    fn now(&mut self) -> u32 {
        unsafe { crate::platform::motion_milliseconds().unwrap_or(0) }
    }
    fn screen_on(&mut self) -> bool {
        #[cfg(not(chaos_p65))]
        use crate::platform::p67_display as display;
        #[cfg(chaos_p65)]
        use crate::platform::watch_display as display;
        display::power() == 2
    }
    fn home(&mut self) -> bool {
        // On .031 the application grid has its own activity. The dial
        // becomes foreground again when exiting via the side button.
        let id = unsafe { top_id() };
        id == 16 || cfg!(chaos_p65) && id == 1
    }
    fn front(&mut self, id: u32) -> bool {
        unsafe { front(id) }
    }
    fn ready(&mut self, id: u32) -> bool {
        unsafe {
            let root = root(id);
            if root == 0 || word(root, 0x2c) & 1 != 0 {
                return false;
            }
            let count: unsafe extern "C" fn(u32) -> i32 = transmute(CHILD_COUNT);
            let ready = count(root) > 0;
            if ready {
                let invalidate: unsafe extern "C" fn(u32) = transmute(S.surface_invalidate);
                invalidate(root);
            }
            ready
        }
    }
    fn create(&mut self, id: u32, closing: bool) -> Option<Surface> {
        unsafe {
            let free = (0..8).find(|&i| OBJECTS[i].load(Ordering::Acquire) == 0)?;
            let parent = frame::top();
            if parent & 3 != 0 || !ram(parent, 0x34) {
                return None;
            }
            let source = if closing {
                if !self.fence() {
                    return None;
                }
                let app_root = root(id);
                if app_root == 0 || word(app_root, 0x2c) & 1 != 0 {
                    return None;
                }
                let snapshot = frame::allocate();
                if snapshot == 0 {
                    return None;
                }
                if !frame::capture(app_root, snapshot) || !self.fence() {
                    // Retain failed captures until a fence can retire them too.
                    EVENTS[free].store(4, Ordering::Release);
                    OBJECTS[free].store(snapshot, Ordering::Release);
                    return Some(Surface {
                        object: snapshot,
                        parent: 0,
                        snapshot,
                    });
                }
                snapshot
            } else {
                let icon = navigation::icon(id);
                if !readable(icon, 1) {
                    return None;
                }
                icon
            };
            let b = crate::components::backend();
            let object = chaos_ui::page_surface(&b, parent as *mut c_void) as u32;
            if object == 0 {
                if closing {
                    EVENTS[free].store(4, Ordering::Release);
                    OBJECTS[free].store(source, Ordering::Release);
                    return Some(Surface {
                        object: source,
                        parent: 0,
                        snapshot: source,
                    });
                }
                return None;
            }
            (b.object_add_flag)(
                object as *mut c_void,
                0x40000 | if closing { 0 } else { chaos_ui::FLAG_CLICKABLE },
            );
            let images = crate::components::image_backend();
            let image = (images.create)(object as *mut c_void, source as *const c_void);
            if image.is_null() {
                crate::platform::lvx_object_delete(object as *mut c_void);
                if closing {
                    EVENTS[free].store(4, Ordering::Release);
                    OBJECTS[free].store(source, Ordering::Release);
                    return Some(Surface {
                        object: source,
                        parent: 0,
                        snapshot: source,
                    });
                }
                return None;
            }
            (b.object_align)(
                image,
                if closing {
                    chaos_ui::ALIGN_TOP_LEFT
                } else {
                    chaos_ui::ALIGN_CENTER
                },
                0,
                0,
            );
            OBJECTS[free].store(object, Ordering::Release);
            EVENTS[free].store(0, Ordering::Release);
            crate::platform::lv_obj_add_event_cb(
                object as *mut c_void,
                event as *const c_void,
                0,
                ptr::null_mut(),
            );
            Some(Surface {
                object,
                parent,
                snapshot: if closing { source } else { 0 },
            })
        }
    }
    fn live(&mut self, s: Surface) -> bool {
        unsafe {
            signal(s.object).is_some_and(|i| EVENTS[i].load(Ordering::Acquire) & 4 == 0)
                && child(s.parent, s.object)
        }
    }
    fn drawn(&mut self, s: Surface) -> bool {
        signal(s.object).is_some_and(|i| EVENTS[i].load(Ordering::Acquire) & 1 != 0)
    }
    fn completed(&mut self, s: Surface) -> bool {
        signal(s.object).is_some_and(|i| EVENTS[i].load(Ordering::Acquire) & 2 != 0)
    }
    fn animate(&mut self, s: Surface, closing: bool, context: &[u32; 14]) {
        unsafe {
            if !self.live(s) {
                return;
            }
            recipe::animate(s.object, completed as *const () as u32, closing, context);
        }
    }
    fn fade(&mut self, s: Surface, opacity: u8) {
        unsafe {
            if !self.live(s) {
                return;
            }
            recipe::opacity(s.object, opacity);
        }
    }
    fn hide(&mut self, s: Surface) {
        unsafe {
            crate::platform::lv_obj_clear_flag(s.object as *mut c_void, 2);
            crate::platform::lvx_object_add_flag(s.object as *mut c_void, 1);
        }
    }
    fn delete(&mut self, s: Surface) {
        unsafe { crate::platform::lvx_object_delete(s.object as *mut c_void) }
    }
    fn free(&mut self, s: Surface) {
        unsafe {
            if s.snapshot != 0 {
                frame::release(s.snapshot);
            }
            if let Some(i) = signal(s.object) {
                OBJECTS[i].store(0, Ordering::Release);
                EVENTS[i].store(0, Ordering::Release);
            }
        }
    }
    fn fence(&mut self) -> bool {
        unsafe { frame_fence() }
    }
    fn show(&mut self, id: u32, context: &[u32; 14]) {
        unsafe {
            SHOW_CONTEXT = recipe::expand(context);
            INPUT = recipe::arguments(false, ptr::addr_of!(SHOW_CONTEXT) as u32);
            OUTPUT = recipe::arguments(true, 0);
            navigation::replay(
                id,
                ptr::addr_of!(INPUT) as u32,
                ptr::addr_of!(OUTPUT) as u32,
            );
        }
    }
    fn animate_root(&mut self, id: u32, context: &[u32; 14]) {
        unsafe {
            let root = root(id);
            if root != 0 {
                recipe::animate(root, 0, false, context);
            }
        }
    }
}
