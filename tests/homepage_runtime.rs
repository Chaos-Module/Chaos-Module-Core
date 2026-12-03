//! Run production homepage + UI adapter + components + IO + resource module
//! together. Only firmware calls are replaced; no sampler/presentation logic is.
#![allow(dead_code, unused_imports)]
use core::ffi::c_void;
use std::sync::{Mutex, atomic::{AtomicBool, AtomicI64, Ordering}};

#[path = "../core/src/generated_symbols.rs"] mod generated_symbols;
#[path = "../core/src/homepage.rs"] mod homepage;
#[path = "../core/src/ui.rs"] mod ui;
#[path = "../core/src/io.rs"] mod io;
#[path = "../core/src/metrics.rs"] mod metrics;

#[derive(Default)]
struct Node {
    kind: &'static str, text: String, opacity: u8, style: usize,
    position: (u32,i32,i32), size: (i32,i32), flags: u32,
    event: usize, value: i32, scroll_dir: u32, dead: bool,
}
struct Timer { callback: unsafe extern "C" fn(*mut c_void), active: bool }
struct File { body: Vec<u8>, position: usize, flags: i32, closed: bool }
struct State { nodes: Vec<Node>, timers: Vec<Timer>, files: Vec<File>, backs: u32, writes: u32 }
static STATE: Mutex<State> = Mutex::new(State {
    nodes: Vec::new(), timers: Vec::new(), files: Vec::new(), backs: 0, writes: 0,
});
static TIME: AtomicI64 = AtomicI64::new(91680); // UTC 01:28 -> current presentation UTC+8 09:28
static FAIL_CPU_LABEL: AtomicBool = AtomicBool::new(false);

fn node(kind: &'static str) -> *mut c_void {
    let mut state = STATE.lock().unwrap();
    state.nodes.push(Node { kind, ..Node::default() });
    state.nodes.len() as *mut c_void
}
fn mutate(p: *mut c_void, update: impl FnOnce(&mut Node)) {
    let mut state = STATE.lock().unwrap();
    let n = &mut state.nodes[p as usize - 1];
    assert!(!n.dead, "write to an object after tree destruction");
    update(n);
    state.writes += 1;
}
fn text_is_visible(text: &str) -> bool {
    STATE.lock().unwrap().nodes.iter().any(|n| n.text == text && n.opacity > 0 && !n.dead)
}
fn active_timers() -> usize { STATE.lock().unwrap().timers.iter().filter(|t| t.active).count() }

mod platform {
    use super::*;
    pub const LV_ALIGN_TOP_LEFT: u32 = 1;
    pub const LV_ALIGN_TOP_MID: u32 = 2;
    pub const LV_OBJ_FLAG_CLICKABLE: u32 = 2;
    pub const LV_OBJ_FLAG_SCROLLABLE: u32 = 16;
    pub const LV_OBJ_FLAG_EVENT_BUBBLE: u32 = 0x4000;
    pub const LV_DIR_VER: u32 = 0xc;
    pub const LV_SCROLLBAR_MODE_OFF: u32 = 0;
    pub use generated_symbols::{FS_O_RDONLY as O_RDONLY, FS_O_WRONLY as O_WRONLY,
        FS_O_CREAT as O_CREAT, FS_O_TRUNC as O_TRUNC};

    pub unsafe fn lv_image_create(_: *mut c_void) -> *mut c_void { node("image") }
    pub unsafe fn lv_image_set_src(image: *mut c_void, source: *const c_void) {
        let s = core::ffi::CStr::from_ptr(source.cast()).to_str().unwrap();
        assert!(s.starts_with("/data/chaos/assets/"));
        mutate(image, |_| {});
    }
    pub unsafe fn lvx_label_create(_: *mut c_void) -> *mut c_void {
        let count = STATE.lock().unwrap().nodes.iter().filter(|n| n.kind == "label" && !n.dead).count();
        if count == 2 && FAIL_CPU_LABEL.swap(false, Ordering::SeqCst) { return core::ptr::null_mut(); }
        node("label")
    }
    pub unsafe fn lvx_label_set_text(label: *mut c_void, text: *const u8) {
        let text = core::ffi::CStr::from_ptr(text.cast()).to_str().unwrap().to_owned();
        mutate(label, |n| n.text = text);
    }
    pub unsafe fn lvx_style_apply(label: *mut c_void, style: usize, opacity: u8, selector: u32) -> i32 {
        assert!(opacity > 0, "regression: invisible runtime text");
        assert_eq!(selector, 0);
        mutate(label, |n| { n.opacity = opacity; n.style = style; });
        0
    }
    pub unsafe fn lvx_object_set_size(obj: *mut c_void, w: i32, h: i32) { mutate(obj, |n| n.size = (w,h)); }
    pub unsafe fn lvx_object_align(obj: *mut c_void, align: u32, x: i32, y: i32) {
        mutate(obj, |n| n.position = (align,x,y));
    }
    pub unsafe fn lv_obj_clear_flag(obj: *mut c_void, flags: u32) { mutate(obj, |n| n.flags &= !flags); }
    pub unsafe fn lvx_object_add_flag(obj: *mut c_void, flags: u32) { mutate(obj, |n| n.flags |= flags); }
    pub unsafe fn lv_obj_set_style_bg_opa(obj: *mut c_void, _: u8, _: u32) { mutate(obj, |_| {}); }
    pub unsafe fn lv_obj_set_style_bg_color(obj: *mut c_void, _: u32, _: u32) { mutate(obj, |_| {}); }
    pub unsafe fn lv_obj_set_style_radius(obj: *mut c_void, _: i32, _: u32) { mutate(obj, |_| {}); }
    pub unsafe fn lv_obj_add_event_cb(obj: *mut c_void, cb: *const c_void, code: u32, _: *mut c_void) {
        assert_eq!(code, 7);
        mutate(obj, |n| n.event = cb as usize);
    }
    pub unsafe fn lv_event_get_code(event: *mut c_void) -> u32 { event as usize as u32 }
    pub unsafe fn activity_page_back() { STATE.lock().unwrap().backs += 1; }
    pub unsafe fn lv_bar_create(_: *mut c_void) -> *mut c_void { node("bar") }
    pub unsafe fn lv_bar_set_range(_: *mut c_void, low: i32, high: i32) { assert_eq!((low,high), (0,100)); }
    pub unsafe fn lv_bar_set_value(bar: *mut c_void, value: i32, animate: u32) {
        assert!((0..=100).contains(&value));
        assert_eq!(animate, 0);
        mutate(bar, |n| n.value = value);
    }
    pub unsafe fn lvx_page_content_create(_: *mut c_void) -> *mut c_void {
        let list = node("content");
        mutate(list, |n| n.flags = LV_OBJ_FLAG_SCROLLABLE);
        list
    }
    pub unsafe fn lv_obj_set_scroll_dir(obj: *mut c_void, dir: u32) {
        assert_eq!(dir, 0xc, "regression: vertical list was configured for right scrolling");
        mutate(obj, |n| n.scroll_dir = dir);
    }
    pub unsafe fn lv_obj_set_scrollbar_mode(_: *mut c_void, _: u32) {}
    pub unsafe fn realtime_seconds() -> Option<i64> { Some(TIME.load(Ordering::SeqCst)) }
    pub unsafe fn lv_timer_create(callback: unsafe extern "C" fn(*mut c_void), period: u32, _: *mut c_void) -> *mut c_void {
        assert_eq!(period, 1000);
        let mut s = STATE.lock().unwrap();
        s.timers.push(Timer { callback, active:true });
        (1000 + s.timers.len()) as *mut c_void
    }
    pub unsafe fn lv_timer_del(timer: *mut c_void) {
        let mut s = STATE.lock().unwrap();
        let t = &mut s.timers[timer as usize - 1001];
        assert!(t.active, "timer deleted twice");
        t.active = false;
    }
    pub unsafe fn fs_open(path: *const u8, flags: i32, _: i32) -> i32 {
        assert_eq!(flags, 1, "regression: Linux read flag supplied to NuttX");
        let path = core::ffi::CStr::from_ptr(path.cast()).to_bytes();
        let bytes: &[u8] = match path {
            b"/proc/cpuload" => b" 67.5%\n",
            b"/proc/meminfo" => b"8388608 2097152 6291456 0 0 0 0 Umem\n",
            b"/proc/fs/usage" => b"littlefs 128M 48M 80M /data\n",
            _ => panic!("unexpected path"),
        };
        let mut s = STATE.lock().unwrap();
        s.files.push(File { body:bytes.to_vec(), position:0, flags, closed:false });
        s.files.len() as i32 - 1
    }
    pub unsafe fn fs_read(fd: i32, output: *mut c_void, cap: u32) -> i32 {
        let mut s = STATE.lock().unwrap();
        let f = &mut s.files[fd as usize];
        assert!(!f.closed);
        if f.flags & 1 == 0 { return -13; }
        let n = 17.min(cap as usize).min(f.body.len()-f.position);
        core::ptr::copy_nonoverlapping(f.body.as_ptr().add(f.position), output.cast::<u8>(), n);
        f.position += n;
        n as i32
    }
    pub unsafe fn fs_close(fd: i32) -> i32 { STATE.lock().unwrap().files[fd as usize].closed = true; 0 }
    pub unsafe fn fs_write(_: i32, _: *const c_void, _: u32) -> i32 { unreachable!() }
}

#[test]
fn homepage_uses_component_clicks_real_samples_and_owner_scoped_timers() {
    chaos_module_resource_monitor::chaos_module_init();
    unsafe { homepage::mount(node("root")); }
    assert_eq!(active_timers(), 2);
    for text in ["09:28", "67.5%", "2.0M/8.0M", "48.0M/128.0M"] {
        assert!(text_is_visible(text), "missing visible production text: {text}");
    }
    let event_callback = {
        let s = STATE.lock().unwrap();
        let hit = s.nodes.iter().find(|n| n.event != 0).expect("back has a callback");
        assert_eq!(hit.position, (1,6,6));
        assert_eq!(hit.size, (72,72));
        assert_eq!(hit.flags & 2, 2);
        assert_eq!(hit.flags & 0x4000, 0);
        let bars: Vec<_> = s.nodes.iter().filter(|n| n.kind == "bar").collect();
        assert_eq!(bars.len(), 2);
        assert_eq!((bars[0].value,bars[1].value), (25,37));
        assert!(bars.iter().all(|bar| bar.size == (284,13)));
        assert!(s.files.iter().all(|f| f.closed));
        hit.event
    };
    let callback: unsafe extern "C" fn(*mut c_void) = unsafe { core::mem::transmute(event_callback) };
    unsafe {
        callback(1usize as *mut c_void); // non-click must not pop the page
        callback(core::ptr::null_mut());
        callback(7usize as *mut c_void);
    }
    assert_eq!(STATE.lock().unwrap().backs, 1);
    unsafe { homepage::pause(); }
    assert_eq!(active_timers(), 0);
    TIME.fetch_add(60, Ordering::SeqCst);
    unsafe { homepage::resume(); homepage::resume(); }
    assert_eq!(active_timers(), 2, "resume must not multiply timers");
    assert!(text_is_visible("09:29"));
    let stale: Vec<_> = STATE.lock().unwrap().timers.iter().map(|t| t.callback).collect();
    unsafe { homepage::unmount(); }
    assert_eq!(active_timers(), 0);
    let writes = {
        let mut s = STATE.lock().unwrap();
        for n in &mut s.nodes { n.dead = true; }
        s.writes
    };
    for callback in stale { unsafe { callback(core::ptr::null_mut()); } }
    assert_eq!(STATE.lock().unwrap().writes, writes);
    unsafe { homepage::resume(); }
    assert_eq!(active_timers(), 0);

    // A missing CPU label must not disable otherwise live memory/storage.
    FAIL_CPU_LABEL.store(true, Ordering::SeqCst);
    unsafe { homepage::mount(node("new-root")); }
    assert_eq!(active_timers(), 2);
    assert!(!text_is_visible("67.5%"));
    assert!(text_is_visible("2.0M/8.0M"));
    assert!(text_is_visible("48.0M/128.0M"));
    unsafe { homepage::unmount(); }
    assert_eq!(active_timers(), 0);
}
