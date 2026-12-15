//! P67 3.101.043 application descriptors, native transitions and image lifetime.
//! Firmware facts and validation scope are recorded in abi/transitions.md.
use crate::transition_runtime::{Backend, Runtime, Surface};
use core::{
    ffi::c_void,
    mem::transmute,
    ptr,
    sync::atomic::{AtomicU32, Ordering},
};
pub type Handler = unsafe extern "C" fn(u32, u32, u32) -> u32;
const REGISTRY: u32 = 0x200eb640;
const TABLE_SLOT: u32 = 0x200eb688;
const TABLE_STOCK: u32 = 0x2cde7d18;
const SHOW: u32 = 0x0ca6cc99;
const CREATE: u32 = 0x0c547699;
const FOREGROUND: u32 = 0x0c547765;
const HIDE: u32 = 0x0c5475f9;
const DESTROY: u32 = 0x0c54751d;
const ENTER: u32 = 0x0ca46249;
const LEAVE: u32 = 0x0ca462d9;
static mut OWNER: u32 = 0;
static mut HANDLER: Option<Handler> = None;
static mut ORIGINAL: u32 = 0;
static mut TABLE: [u32; 15] = [0; 15];
static mut TIMER: *mut c_void = ptr::null_mut();
static mut RUNTIME: Runtime = Runtime::new();
static mut BUSY: bool = false;
static mut CONTEXT: [u32; 14] = [0; 14];
static mut SHOW_CONTEXT: [u32; 14] = [0; 14];
static mut INPUT: [u32; 2] = [0; 2];
static mut OUTPUT: [u32; 2] = [0; 2];
// Events write only atomics, including when a native API dispatches synchronously.
static OBJECTS: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];
static EVENTS: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];
fn within(p: u32, n: u32, start: u32, end: u32) -> bool {
    p >= start && p.checked_add(n).is_some_and(|last| last <= end)
}
fn ram(p: u32, n: u32) -> bool {
    // P67 has 32 MiB PSRAM. Heap objects and native lv_anim_t instances use
    // the data alias, while 0x1c.. is the separate executable alias.
    within(p, n, 0x20000000, 0x20160000)
        || within(p, n, 0x3c000000, 0x3e000000)
        || within(p, n, 0x38000000, 0x3a000000)
}
fn readable(p: u32, n: u32) -> bool {
    ram(p, n)
        || within(p, n, 0x00200000, 0x00360000)
        || within(p, n, 0x1c000000, 0x1e000000)
        || within(p, n, 0x0c000000, 0x0d000000)
        || within(p, n, 0x2c000000, 0x2d000000)
}
unsafe fn word(p: u32, o: u32) -> u32 {
    ((p + o) as *const u32).read_volatile()
}
unsafe fn half(p: u32, o: u32) -> u32 {
    ((p + o) as *const u16).read_volatile() as u32
}
unsafe fn put(p: u32, o: u32, v: u32) {
    ((p + o) as *mut u32).write_volatile(v)
}
unsafe fn record(id: u32) -> u32 {
    let table = word(REGISTRY, 0x18);
    if table & 3 != 0 || !readable(table, 0x50) {
        return 0;
    }
    let address = word(table, 0x4c);
    if address & 1 == 0 || !readable(address, 2) {
        return 0;
    }
    let lookup: unsafe extern "C" fn(u32) -> u32 = transmute(address as usize);
    let app = lookup(id);
    if app & 3 == 0 && ram(app, 0x68) && half(app, 0x16) == id {
        app
    } else {
        0
    }
}
unsafe fn root(id: u32) -> u32 {
    let app = record(id);
    if app == 0 {
        return 0;
    }
    let proxy = word(app, 4);
    if !ram(proxy, 0x3a) {
        return 0;
    }
    let root = word(proxy, 0x2c);
    if ram(root, 0x34) {
        root
    } else {
        0
    }
}
unsafe fn top_page() -> u32 {
    let manager = 0x2013ede4;
    let count = half(manager, 0);
    let index = half(manager, 2);
    if count == 0 || index == 0 || index > count {
        return 0;
    }
    let get: unsafe extern "C" fn(u32, u32) -> u32 = transmute(0x0ca6a7cdusize);
    let page = get(manager, index - 1);
    if ram(page, 0x34) {
        page
    } else {
        0
    }
}
/// Re-resolve the current descriptor each time. Only compare these values,
/// never dereference a descriptor or view saved by a previous input callback.
pub(crate) unsafe fn cursor_page() -> [u32; 4] {
    let descriptor = top_page();
    if descriptor == 0 {
        return [0; 4];
    }
    let ids = word(descriptor, 0x14);
    let dial = ids >> 16 == 16 && super::p67_display::showing_dial();
    [descriptor, ids, word(descriptor, 0x30), dial as u32]
}
/// Resolve only the currently mounted native activity. Home panels have
/// independent lifetimes and are enumerated by the home adapter instead.
#[cfg(feature = "cube-intake")]
pub(crate) unsafe fn foreground_resource_root() -> u32 {
    let page = top_page();
    if page == 0 {
        return 0;
    }
    let id = half(page, 0x16);
    if matches!(id, 0 | 16 | 0xffff) || id == crate::app::app_id() as u32 {
        return 0;
    }
    let view = word(page, 0x30);
    if ram(view, 64) && word(view, 0x2c) & 1 == 0 { view } else { 0 }
}
unsafe fn top_id() -> u32 {
    let page = top_page();
    if page == 0 {
        0xffff
    } else {
        half(page, 0x16)
    }
}
unsafe fn child(parent: u32, object: u32) -> bool {
    if !ram(parent, 0x34) || object == 0 {
        return false;
    }
    let count: unsafe extern "C" fn(u32) -> i32 = transmute(0x0c5881d9usize);
    let get: unsafe extern "C" fn(u32, u32) -> u32 = transmute(0x0c5886e1usize);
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
    let page_root = word(page, 0x30);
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
    if ram(animation, 4) {
        if let Some(i) = signal(word(animation, 0)) {
            EVENTS[i].fetch_or(2, Ordering::Release);
        }
    }
}
unsafe fn context(input: u32) -> [u32; 14] {
    let init: unsafe extern "C" fn(*mut u32) = transmute(0x0ca45609usize);
    let mut values = [0; 14];
    init(values.as_mut_ptr());
    values[2] = 0x33;
    values[9] = 168;
    values[10] = 240;
    if input & 3 == 0 && readable(input, 8) && word(input, 0) == ENTER {
        let data = word(input, 4);
        if data & 3 == 0 && readable(data, 56) {
            for i in 0..14 {
                values[i] = word(data, i as u32 * 4);
            }
        }
    }
    values[11] = 200;
    values[12] = 0;
    // Native animation-list pointer is never borrowed beyond show callback.
    values[13] = 0;
    values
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
unsafe fn patch(app: u32, restore: bool) {
    let entries = [
        (0x4c, CREATE, on_create as *const () as u32),
        (0x50, FOREGROUND, on_foreground as *const () as u32),
        (0x5c, HIDE, on_hide as *const () as u32),
        (0x64, DESTROY, on_destroy as *const () as u32),
    ];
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
}
unsafe extern "C" fn on_create(app: u32, parent: u32, data: u32) -> u32 {
    let id = half(app, 0x16);
    let stock: unsafe extern "C" fn(u32, u32, u32) -> u32 = transmute(CREATE as usize);
    let result = stock(app, parent, data);
    if !BUSY && duration(id, 1) != 0 {
        with_runtime(|runtime, _| runtime.queue(id, CONTEXT));
    }
    result
}
unsafe extern "C" fn on_foreground(app: u32) {
    let id = half(app, 0x16);
    let stock: unsafe extern "C" fn(u32) = transmute(FOREGROUND as usize);
    stock(app);
    if !BUSY && duration(id, 1) != 0 {
        with_runtime(|runtime, _| runtime.queue(id, CONTEXT));
    }
}
unsafe fn before_close(app: u32) {
    if BUSY || !ram(app, 0x68) {
        return;
    }
    let id = half(app, 0x16);
    let proxy = word(app, 4);
    if !ram(proxy, 0x3a)
        || ((proxy + 0x39) as *const u8).read_volatile() == 0
        || duration(id, 2) == 0
    {
        return;
    }
    let mut close = context(0);
    // OUT uses the firmware defaults, alpha 255->0 and scale 256->204.
    // The IN recipe's 0x33 starting scale must never leak into this context.
    close[..4].fill(0x7fff);
    close[9] = CONTEXT[9];
    close[10] = CONTEXT[10];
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
unsafe extern "C" fn on_show(id: u32, arg: u32, input: u32, output: u32) -> u32 {
    if id > 255 {
        let app = record(id);
        if app != 0
            && (word(app, 0x4c) == CREATE || word(app, 0x4c) == on_create as *const () as u32)
        {
            patch(app, false);
            if !BUSY {
                let mut owns = false;
                with_runtime(|runtime, _| owns = runtime.owns(id));
                if owns {
                    return 0;
                }
                CONTEXT = context(input);
                let valid_in = input == 0
                    || input & 3 == 0 && readable(input, 8) && matches!(word(input, 0), 0 | ENTER);
                let valid_out = output == 0
                    || output & 3 == 0
                        && readable(output, 8)
                        && matches!(word(output, 0), 0 | LEAVE)
                        && word(output, 4) == 0;
                if duration(id, 1) != 0 && arg == 0 && valid_in && valid_out {
                    let mut accepted = false;
                    with_runtime(|runtime, b| accepted = runtime.open(b, id, CONTEXT));
                    if accepted {
                        return 0;
                    }
                }
                with_runtime(|runtime, b| {
                    runtime.cancel_open(b, true);
                    runtime.cancel_close(b);
                });
            }
        }
    }
    let stock: unsafe extern "C" fn(u32, u32, u32, u32) -> u32 = transmute(SHOW as usize);
    stock(id, arg, input, output)
}
unsafe extern "C" fn tick(_timer: *mut c_void) {
    with_runtime(|runtime, b| runtime.tick(b));
}

#[inline(never)]
pub unsafe fn configure(owner: u32, handler: Option<Handler>) -> i32 {
    if OWNER != 0 && OWNER != owner {
        return -16;
    }
    if handler.is_none() {
        if OWNER == 0 {
            return 0;
        }
        with_runtime(|runtime, b| runtime.stop(b));
        HANDLER = None;
        OWNER = 0;
        // Enumerate live descriptors, never dereference a cached freed pointer.
        let head = word(REGISTRY, 0);
        if ram(head, 8) {
            let mut node = word(head, 4);
            for _ in 0..256 {
                if node == head || !ram(node, 0x12) {
                    break;
                }
                let id = half(node, 0x10);
                if id > 255 {
                    let app = record(id);
                    if app != 0 {
                        patch(app, true);
                    }
                }
                node = word(node, 4);
            }
        }
        if word(TABLE_SLOT, 0) == ptr::addr_of!(TABLE) as u32 {
            let unchanged = (0..15).all(|i| {
                let expected = if i == 6 {
                    on_show as *const () as u32
                } else {
                    word(TABLE_STOCK, i as u32 * 4)
                };
                TABLE[i] == expected
            });
            if unchanged {
                put(TABLE_SLOT, 0, ORIGINAL);
            } else if TABLE[6] == on_show as *const () as u32 {
                // A third party edited our copied table in place. Keep those
                // entries and restore only the show slot we own.
                TABLE[6] = SHOW;
            }
        }
        ORIGINAL = 0;
        // Keep the single maintenance timer alive to retire in-flight native
        // animations. It holds Core callbacks only, never the stopped Cube.
        return 0;
    }
    if ORIGINAL == 0 {
        let current = word(TABLE_SLOT, 0);
        if current & 3 != 0 || !readable(current, 60) {
            return -95;
        }
        for i in 0..15 {
            if word(current, i * 4) != word(TABLE_STOCK, i * 4) {
                return -95;
            }
        }
        if TIMER.is_null() {
            TIMER = crate::platform::lv_timer_create(tick, 20, ptr::null_mut());
            if TIMER.is_null() {
                return -12;
            }
        }
        for i in 0..15 {
            TABLE[i] = word(current, i as u32 * 4);
        }
        TABLE[6] = on_show as *const () as u32;
        ORIGINAL = current;
        core::arch::asm!("dmb", options(nostack, preserves_flags));
        put(TABLE_SLOT, 0, ptr::addr_of!(TABLE) as u32);
    } else if word(TABLE_SLOT, 0) != ptr::addr_of!(TABLE) as u32 {
        return -16;
    }
    HANDLER = handler;
    OWNER = owner;
    0
}

pub(crate) unsafe fn frame_idle() -> bool {
    Native::idle()
}
/// Wait for outstanding image reads under the same balanced PM lock as transitions.
pub(crate) unsafe fn frame_fence() -> bool {
    Native.fence()
}
struct Native;
impl Native {
    unsafe fn display() -> u32 {
        let f: unsafe extern "C" fn() -> u32 =
            transmute(crate::generated_symbols::SYMBOLS.display_get_default);
        f()
    }
    unsafe fn idle() -> bool {
        let display = Self::display();
        if !ram(display, 684) || ((display + 58) as *const u8).read_volatile() & 2 != 0 {
            return false;
        }
        let mut layer = word(display, 680);
        for _ in 0..16 {
            if layer == 0 {
                return true;
            }
            if !ram(layer, 120) || word(layer, 100) != 0 {
                return false;
            }
            layer = word(layer, 108);
        }
        false
    }
}
impl Backend for Native {
    fn now(&mut self) -> u32 {
        unsafe { crate::platform::motion_milliseconds().unwrap_or(0) }
    }
    fn screen_on(&mut self) -> bool {
        unsafe { (0x2013fbd2 as *const u8).read_volatile() == 2 }
    }
    fn home(&mut self) -> bool {
        unsafe { top_id() == 16 }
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
            let count: unsafe extern "C" fn(u32) -> i32 = transmute(0x0c5881d9usize);
            let ready = count(root) > 0;
            if ready {
                let invalidate: unsafe extern "C" fn(u32) = transmute(0x0c10cbb5usize);
                invalidate(root);
            }
            ready
        }
    }
    fn create(&mut self, id: u32, closing: bool) -> Option<Surface> {
        unsafe {
            let free = (0..8).find(|&i| OBJECTS[i].load(Ordering::Acquire) == 0)?;
            let display = Self::display();
            if !ram(display, 4) {
                return None;
            }
            let top: unsafe extern "C" fn(u32) -> u32 = transmute(0x0cac0219usize);
            let parent = top(display);
            if !ram(parent, 0x34) {
                return None;
            }
            let source = if closing {
                if !self.fence() {
                    return None;
                }
                let alloc: unsafe extern "C" fn(u32, u32, u32, u32) -> u32 =
                    transmute(0x0c587f39usize);
                let app_root = root(id);
                if app_root == 0 || word(app_root, 0x2c) & 1 != 0 {
                    return None;
                }
                let snapshot = alloc(336, 480, 15, 0);
                if snapshot == 0 {
                    return None;
                }
                let capture: unsafe extern "C" fn(u32, u32, u32) -> i32 =
                    transmute(0x0cac0879usize);
                if capture(app_root, 15, snapshot) != 1 || !self.fence() {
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
                let node = crate::platform::app_lookup(id) as u32;
                if !ram(node, 16) {
                    return None;
                }
                let icon = word(node, 12);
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
            let f: unsafe extern "C" fn(u32, u32, *const u32) =
                transmute(if closing { LEAVE } else { ENTER } as usize);
            f(s.object, completed as *const () as u32, context.as_ptr());
        }
    }
    fn fade(&mut self, s: Surface, opacity: u8) {
        unsafe {
            if !self.live(s) {
                return;
            }
            let set: unsafe extern "C" fn(u32, u32, u32, u32) = transmute(0x002bd925usize);
            set(s.object, 95, opacity as u32, 0);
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
                let drop_cache: unsafe extern "C" fn(u32) = transmute(0x0c5890d1usize);
                drop_cache(s.snapshot);
                let destroy: unsafe extern "C" fn(u32) = transmute(0x0cac0db9usize);
                destroy(s.snapshot);
            }
            if let Some(i) = signal(s.object) {
                OBJECTS[i].store(0, Ordering::Release);
                EVENTS[i].store(0, Ordering::Release);
            }
        }
    }
    fn fence(&mut self) -> bool {
        unsafe {
            if !Self::idle() {
                return false;
            }
            let stay: unsafe extern "C" fn(u32) -> i32 = transmute(0x0c1a78f1usize);
            let relax: unsafe extern "C" fn(u32) -> i32 = transmute(0x0c1a79b5usize);
            let fence: unsafe extern "C" fn() -> i32 = transmute(0x0c187bb1usize);
            stay(0x200eb538);
            let result = fence();
            core::arch::asm!("dsb", "isb", options(nostack, preserves_flags));
            relax(0x200eb538);
            result == 0 && Self::idle()
        }
    }
    fn show(&mut self, id: u32, context: &[u32; 14]) {
        unsafe {
            SHOW_CONTEXT = *context;
            INPUT = [ENTER, ptr::addr_of!(SHOW_CONTEXT) as u32];
            OUTPUT = [LEAVE, 0];
            let f: unsafe extern "C" fn(u32, u32, u32, u32) -> u32 = transmute(SHOW as usize);
            f(
                id,
                0,
                ptr::addr_of!(INPUT) as u32,
                ptr::addr_of!(OUTPUT) as u32,
            );
        }
    }
    fn animate_root(&mut self, id: u32, context: &[u32; 14]) {
        unsafe {
            let f: unsafe extern "C" fn(u32, u32, *const u32) = transmute(ENTER as usize);
            let root = root(id);
            if root != 0 {
                f(root, 0, context.as_ptr());
            }
        }
    }
}
