//! Run legacy/probe homepage + UI adapter + components + IO + resource module
//! together. Only firmware calls are replaced; no sampler/presentation logic is.
#![allow(dead_code, unused_imports)]
use core::ffi::c_void;
use std::sync::{
    atomic::{AtomicBool, AtomicI64, Ordering},
    Mutex,
};

#[path = "../core/src/about_data.rs"]
mod about_data;
#[path = "../core/src/components.rs"]
mod components;
#[path = "../core/src/core_pages.rs"]
mod core_pages;
#[path = "../core/src/generated_symbols.rs"]
mod generated_symbols;
#[path = "../core/src/homepage_legacy.rs"]
mod homepage;
#[path = "../core/src/io.rs"]
mod io;
#[path = "../core/src/metrics.rs"]
mod metrics;
#[path = "../core/src/ui.rs"]
mod ui;

mod app {
    pub const LAUNCHER_ICON: &[u8] = b"/data/chaos/assets/host-tests/chaos_icon.bin\0";
    pub fn registered() -> bool {
        true
    }
    pub fn app_id() -> u16 {
        0xc8
    }
    #[repr(C)]
    pub struct FirmwarePageDescriptor {
        pub page_id: u16,
    }
}

#[derive(Default)]
struct Node {
    kind: &'static str,
    text: String,
    opacity: u8,
    style: usize,
    position: (u32, i32, i32),
    size: (i32, i32),
    flags: u32,
    event: usize,
    value: i32,
    scroll_dir: u32,
    dead: bool,
    parent: usize,
    color: u32,
    background: u32,
    radius: i32,
    flat: bool,
    scroll_x: i32,
}
struct Timer {
    callback: unsafe extern "C" fn(*mut c_void),
    active: bool,
}
struct File {
    body: Vec<u8>,
    position: usize,
    flags: i32,
    closed: bool,
}
struct State {
    nodes: Vec<Node>,
    timers: Vec<Timer>,
    files: Vec<File>,
    backs: u32,
    writes: u32,
}
static STATE: Mutex<State> = Mutex::new(State {
    nodes: Vec::new(),
    timers: Vec::new(),
    files: Vec::new(),
    backs: 0,
    writes: 0,
});
static TIME: AtomicI64 = AtomicI64::new(91680); // UTC 01:28 -> current presentation UTC+8 09:28
static FAIL_CPU_LABEL: AtomicBool = AtomicBool::new(false);
static PROPERTY_FAIL: AtomicBool = AtomicBool::new(false);
static TEST_LOCK: Mutex<()> = Mutex::new(());
static NAVIGATION: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn node(kind: &'static str) -> *mut c_void {
    let mut state = STATE.lock().unwrap();
    state.nodes.push(Node {
        kind,
        ..Node::default()
    });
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
    STATE.lock().unwrap().nodes.iter().any(|n| {
        (n.text.replace('\n', "") == text
            || n.text.split_whitespace().collect::<Vec<_>>().join(" ") == text)
            && n.opacity > 0
            && !n.dead
    })
}
fn active_timers() -> usize {
    STATE
        .lock()
        .unwrap()
        .timers
        .iter()
        .filter(|t| t.active)
        .count()
}

#[test]
fn shared_cards_accept_custom_rgb_without_changing_default_geometry() {
    let _guard = TEST_LOCK.lock().unwrap();
    let b = components::backend();
    let root = node("color-root");
    for rgb in [0x2478F5, 0xF52427, 0x19AB70] {
        let card = unsafe {
            chaos_ui::card_with_background(&b, root, chaos_ui::CardSpec::at(6, 12, 106), rgb)
        };
        let state = STATE.lock().unwrap();
        let card = &state.nodes[card as usize - 1];
        assert_eq!(
            (card.background, card.size, card.radius, card.position),
            (rgb, (324, 106), 36, (1, 6, 12))
        );
        assert_eq!(card.flags & 16, 0);
    }
    let card = unsafe { chaos_ui::card(&b, root, chaos_ui::CardSpec::at(6, 12, 106)) };
    assert_eq!(
        STATE.lock().unwrap().nodes[card as usize - 1].background,
        0x262626
    );
}

#[test]
fn existing_native_labels_resize_for_long_and_short_values_without_losing_clicks() {
    let _guard = TEST_LOCK.lock().unwrap();
    let object = node("native-value");
    mutate(object, |n| {
        n.flags = 2 | 16;
        n.event = 0x123;
        n.style = 77;
    });
    let b = components::backend();
    for title in ["小米手环11 Pro 陶瓷版", "S4", "小米手环10 Pro 陶瓷版"] {
        let bytes = format!("{title}\0");
        let height = unsafe {
            chaos_ui::fit_existing_label(
                &b,
                object,
                bytes.as_bytes(),
                chaos_ui::ExistingLabelLayout {
                    width: 304,
                    wrap_width: 304,
                    font_size: 32,
                    line_height: 42,
                    bottom_padding: 8,
                },
            )
        }
        .unwrap();
        let state = STATE.lock().unwrap();
        let label = &state.nodes[object as usize - 1];
        assert_eq!(label.text.replace('\n', ""), title);
        if title.ends_with("陶瓷版") {
            assert_eq!(
                label.text,
                format!("{}\n版", title.strip_suffix("版").unwrap())
            );
        }
        assert_eq!(label.size, (304, height));
        assert_eq!(label.flags, 2);
        assert_eq!((label.event, label.style), (0x123, 77));
        assert_eq!(height, label.text.lines().count() as i32 * 42 + 8);
        assert_eq!(height > 50, title != "S4");
    }
}

#[path = "../core/src/agreement.rs"]
mod agreement;
#[path = "../core/src/homepage/initializing.rs"]
mod initializing;
#[path = "../core/src/cube_startup.rs"]
mod startup;
mod cube_intake {
    pub(crate) use super::startup;
    pub fn agreement_changed() {}
}

#[test]
fn full_first_run_tracks_only_selected_slots_and_waits_for_activation() {
    let _guard = TEST_LOCK.lock().unwrap();
    reset();
    let batch = startup::Batch::<23>::new();
    assert!(!batch.visible());
    batch.begin(|_| false);
    assert!(batch.progress(|_| true).is_none());
    batch.begin(|i| i < 21); // closed and external slots excluded
    batch.observe(22, false, Some(true));
    let get = || batch.progress(|i| i == 11).unwrap();
    let start = get();
    assert_eq!((start.total, start.ready, start.next), (21, 0, Some(0)));
    unsafe extern "C" fn click(_: *mut c_void) {}
    let mut page = unsafe { initializing::Page::mount(node("first-run"), click).unwrap() };
    let draw = |page: &mut initializing::Page, p, ms| unsafe {
        page.paint(p, "资源监测\0".as_bytes(), Some(ms))
    };
    assert!(!draw(&mut page, start, 1));
    let count = STATE.lock().unwrap().nodes.len();
    assert!(text_is_visible("正在加载资源监测") && text_is_visible("0%"));
    for i in 0..11 {
        batch.observe(i, false, Some(true));
    }
    batch.observe(11, true, None);
    batch.observe(12, true, None);
    let mid = get();
    assert_eq!((mid.ready, mid.next), (12, Some(12)));
    assert!(!draw(&mut page, mid, 800));
    assert!(text_is_visible("57%") && text_is_visible("正在加载资源监测"));
    let writes = {
        let state = STATE.lock().unwrap();
        let bar = state.nodes.iter().find(|n| n.kind == "bar").unwrap();
        assert_eq!(
            (bar.value, bar.size, bar.position),
            (57, (240, 10), (1, 48, 279))
        );
        assert!(!state
            .nodes
            .iter()
            .any(|n| n.text.contains('·') || n.text.contains('/')));
        state.writes
    };
    assert!(!draw(&mut page, mid, 1500));
    assert_eq!(STATE.lock().unwrap().writes, writes);
    assert!(!page.can_continue);
    for i in 11..21 {
        batch.observe(i, false, Some(true));
    }
    let done = get();
    assert!(!draw(&mut page, done, 2000));
    assert!(text_is_visible("初始化完成") && text_is_visible("100%"));
    assert!(draw(&mut page, done, 2400));
    assert_eq!(STATE.lock().unwrap().nodes.len(), count);
    assert_eq!(active_timers(), 0);
    batch.dismiss();
    assert!(batch.progress(|_| true).is_none());
}

#[test]
fn first_run_never_reports_false_success_or_traps_a_stalled_user() {
    let _guard = TEST_LOCK.lock().unwrap();
    reset();
    unsafe extern "C" fn click(_: *mut c_void) {}
    let mut page = unsafe { initializing::Page::mount(node("first-run"), click).unwrap() };
    let batch = startup::Batch::<2>::new();
    batch.begin(|_| true);
    let mut draw = |t| unsafe {
        assert!(!page.paint(batch.progress(|_| false).unwrap(), b"Cube\0", Some(t)));
        page.can_continue
    };
    assert!(!draw(0));
    assert!(draw(30_000));
    assert!(text_is_visible("加载时间较长"));
    batch.observe(0, false, Some(true));
    assert!(!draw(31_000));
    batch.observe(1, false, Some(false));
    assert!(draw(32_000));
    assert!(text_is_visible("部分模块未能加载") && text_is_visible("50%"));
    assert!(!text_is_visible("初始化完成"));
}
static TARGET: AtomicI64 = AtomicI64::new(0);
static REMAINING: AtomicI64 = AtomicI64::new(0);
mod platform {
    use super::*;
    pub const LIST_INDICATOR_EVENTS: (u32, u32) = (12, 36);
    pub fn motion_event_object(_: *mut c_void) -> *mut c_void {
        TARGET.load(Ordering::Relaxed) as _
    }
    pub fn list_scroll_bottom(_: *mut c_void) -> i32 {
        REMAINING.load(Ordering::Relaxed) as _
    }
    pub fn list_scroll_y(_: *mut c_void) -> i32 {
        1800 - list_scroll_bottom(core::ptr::null_mut())
    }
    pub const LV_ALIGN_TOP_LEFT: u32 = 1;
    pub const LV_ALIGN_TOP_MID: u32 = 2;
    pub const LV_OBJ_FLAG_CLICKABLE: u32 = 2;
    pub const LV_OBJ_FLAG_SCROLLABLE: u32 = 16;
    pub const LV_OBJ_FLAG_EVENT_BUBBLE: u32 = 0x4000;
    pub const LV_DIR_VER: u32 = 0xc;
    pub const LV_SCROLLBAR_MODE_OFF: u32 = 0;
    pub type LvTimerCb = unsafe extern "C" fn(*mut c_void);
    pub use generated_symbols::{
        FS_O_CREAT as O_CREAT, FS_O_RDONLY as O_RDONLY, FS_O_TRUNC as O_TRUNC,
        FS_O_WRONLY as O_WRONLY,
    };

    pub unsafe fn lv_image_create(_: *mut c_void) -> *mut c_void {
        node("image")
    }
    pub unsafe fn lv_image_set_src(image: *mut c_void, source: *const c_void) {
        let s = core::ffi::CStr::from_ptr(source.cast()).to_str().unwrap();
        assert!(s.starts_with("/data/chaos/assets/"));
        mutate(image, |_| {});
    }
    pub unsafe fn lvx_label_create(parent: *mut c_void) -> *mut c_void {
        let count = STATE
            .lock()
            .unwrap()
            .nodes
            .iter()
            .filter(|n| n.kind == "label" && !n.dead)
            .count();
        // Header owns clock, back hit and more hit before the CPU readout.
        if count == 3 && FAIL_CPU_LABEL.swap(false, Ordering::SeqCst) {
            return core::ptr::null_mut();
        }
        let object = node("label");
        mutate(object, |n| n.parent = parent as usize);
        object
    }
    pub unsafe fn object_create(parent: *mut c_void) -> *mut c_void {
        let object = node("object");
        mutate(object, |n| n.parent = parent as usize);
        object
    }
    pub unsafe fn lvx_object_delete(object: *mut c_void) {
        mutate(object, |n| n.dead = true);
    }
    pub unsafe fn object_remove_styles(object: *mut c_void) {
        mutate(object, |n| n.flat = true);
    }
    pub unsafe fn text_color(object: *mut c_void, color: u32) {
        mutate(object, |n| n.color = color);
    }
    pub unsafe fn text_opacity(object: *mut c_void, opacity: u8) {
        mutate(object, |n| n.opacity = opacity);
    }
    pub fn runtime_property(key: &[u8], output: &mut [u8; 256]) -> bool {
        if PROPERTY_FAIL.load(Ordering::SeqCst) {
            return false;
        }
        let text: &[u8] = match key {
            b"ro.product.model\0" => b"Xiaomi Smart Band 10 Pro Ceramic\0",
            b"ro.build.version\0" => b"3.101.043\0",
            _ => panic!("unexpected property"),
        };
        output[..text.len()].copy_from_slice(text);
        true
    }
    pub fn runtime_model(output: &mut [u8; 256]) -> bool {
        runtime_property(b"ro.product.model\0", output)
    }
    pub unsafe fn activity_page_goto(key: u32, _: u32, _: u32, _: u32) -> i32 {
        NAVIGATION.lock().unwrap().push(key);
        0
    }
    pub unsafe fn lvx_label_set_text(label: *mut c_void, text: *const u8) {
        let text = core::ffi::CStr::from_ptr(text.cast())
            .to_str()
            .unwrap()
            .to_owned();
        mutate(label, |n| n.text = text);
    }
    pub unsafe fn lvx_style_apply(
        label: *mut c_void,
        style: usize,
        opacity: u8,
        selector: u32,
    ) -> i32 {
        assert!(opacity > 0, "regression: invisible runtime text");
        assert_eq!(selector, 0);
        mutate(label, |n| {
            n.opacity = opacity;
            n.style = style;
        });
        0
    }
    pub unsafe fn lvx_object_set_size(obj: *mut c_void, w: i32, h: i32) {
        mutate(obj, |n| n.size = (w, h));
    }
    pub unsafe fn lvx_object_align(obj: *mut c_void, align: u32, x: i32, y: i32) {
        mutate(obj, |n| n.position = (align, x, y));
    }
    pub unsafe fn lv_obj_clear_flag(obj: *mut c_void, flags: u32) {
        mutate(obj, |n| n.flags &= !flags);
    }
    pub unsafe fn lvx_object_add_flag(obj: *mut c_void, flags: u32) {
        mutate(obj, |n| n.flags |= flags);
    }
    pub unsafe fn lv_obj_set_style_bg_opa(obj: *mut c_void, _: u8, _: u32) {
        mutate(obj, |_| {});
    }
    pub unsafe fn lv_obj_set_style_bg_color(obj: *mut c_void, color: u32, _: u32) {
        mutate(obj, |n| n.background = color);
    }
    pub unsafe fn lv_obj_set_style_radius(obj: *mut c_void, radius: i32, _: u32) {
        mutate(obj, |n| n.radius = radius);
    }
    pub unsafe fn lv_obj_add_event_cb(
        obj: *mut c_void,
        cb: *const c_void,
        code: u32,
        _: *mut c_void,
    ) {
        assert!(matches!(code, 7 | 12));
        mutate(obj, |n| n.event = cb as usize);
    }
    pub unsafe fn lv_event_get_code(event: *mut c_void) -> u32 {
        event as usize as u32
    }
    pub unsafe fn activity_page_back() {
        STATE.lock().unwrap().backs += 1;
    }
    pub unsafe fn lv_bar_create(_: *mut c_void) -> *mut c_void {
        node("bar")
    }
    pub unsafe fn lv_bar_set_range(_: *mut c_void, low: i32, high: i32) {
        assert_eq!((low, high), (0, 100));
    }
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
        assert_eq!(
            dir, 0xc,
            "regression: vertical list was configured for right scrolling"
        );
        mutate(obj, |n| n.scroll_dir = dir);
    }
    pub unsafe fn lv_obj_set_scrollbar_mode(_: *mut c_void, _: u32) {}
    pub unsafe fn keyboard_scroll_x(obj: *mut c_void) -> i32 {
        STATE.lock().unwrap().nodes[obj as usize - 1].scroll_x
    }
    pub unsafe fn keyboard_scroll_to_x(obj: *mut c_void, x: i32) {
        mutate(obj, |n| n.scroll_x = x);
    }

    pub unsafe fn realtime_seconds() -> Option<i64> {
        Some(TIME.load(Ordering::SeqCst))
    }
    pub unsafe fn lv_timer_create(
        callback: unsafe extern "C" fn(*mut c_void),
        period: u32,
        _: *mut c_void,
    ) -> *mut c_void {
        assert_eq!(period, 1000);
        let mut s = STATE.lock().unwrap();
        s.timers.push(Timer {
            callback,
            active: true,
        });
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
        s.files.push(File {
            body: bytes.to_vec(),
            position: 0,
            flags,
            closed: false,
        });
        s.files.len() as i32 - 1
    }
    pub unsafe fn fs_read(fd: i32, output: *mut c_void, cap: u32) -> i32 {
        let mut s = STATE.lock().unwrap();
        let f = &mut s.files[fd as usize];
        assert!(!f.closed);
        if f.flags & 1 == 0 {
            return -13;
        }
        let n = 17.min(cap as usize).min(f.body.len() - f.position);
        core::ptr::copy_nonoverlapping(f.body.as_ptr().add(f.position), output.cast::<u8>(), n);
        f.position += n;
        n as i32
    }
    pub unsafe fn fs_close(fd: i32) -> i32 {
        STATE.lock().unwrap().files[fd as usize].closed = true;
        0
    }
    pub unsafe fn fs_write(_: i32, _: *const c_void, _: u32) -> i32 {
        unreachable!()
    }
}

#[test]
fn homepage_uses_component_clicks_real_samples_and_owner_scoped_timers() {
    let _lock = TEST_LOCK.lock().unwrap();
    reset();
    chaos_module_resource_monitor::chaos_module_init();
    unsafe {
        homepage::mount(node("root"));
    }
    assert_eq!(active_timers(), 2);
    for text in [
        "09:28",
        "67.5%",
        "2.0M/8.0M",
        "48.0M/128.0M",
        "工具",
        "更多",
    ] {
        assert!(
            text_is_visible(text),
            "missing visible production text: {text}"
        );
    }
    assert!(
        !text_is_visible("文件管理"),
        "an inactive module must not have a homepage entry"
    );
    let event_callback = {
        let s = STATE.lock().unwrap();
        let hit = s
            .nodes
            .iter()
            .find(|n| n.event != 0)
            .expect("back has a callback");
        assert_eq!(hit.position, (1, 6, 6));
        assert_eq!(hit.size, (72, 72));
        assert_eq!(hit.flags & 2, 2);
        assert_eq!(hit.flags & 0x4000, 0);
        let bars: Vec<_> = s.nodes.iter().filter(|n| n.kind == "bar").collect();
        assert_eq!(bars.len(), 2);
        assert_eq!((bars[0].value, bars[1].value), (25, 37));
        assert!(bars.iter().all(|bar| bar.size == (284, 13)));
        assert!(s.files.iter().all(|f| f.closed));
        hit.event
    };
    let callback: unsafe extern "C" fn(*mut c_void) =
        unsafe { core::mem::transmute(event_callback) };
    unsafe {
        callback(1usize as *mut c_void); // non-click must not pop the page
        callback(core::ptr::null_mut());
        callback(7usize as *mut c_void);
    }
    assert_eq!(STATE.lock().unwrap().backs, 1);
    let more = STATE
        .lock()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.position == (1, 258, 6) && n.event != 0)
        .unwrap()
        .event;
    let more: unsafe extern "C" fn(*mut c_void) = unsafe { core::mem::transmute(more) };
    unsafe {
        more(7usize as *mut c_void);
    }
    assert_eq!(NAVIGATION.lock().unwrap().last(), Some(&0x00c80001));
    let action = {
        let s = STATE.lock().unwrap();
        let title = s
            .nodes
            .iter()
            .find(|n| n.text == "工具" && !n.dead)
            .unwrap();
        assert_eq!(title.position, (1, 20, 413));
        let caption = s
            .nodes
            .iter()
            .find(|n| n.text == "更多" && !n.dead)
            .unwrap();
        assert_eq!(caption.position, (7, 20, 0));
        let card = &s.nodes[caption.parent - 1];
        assert_eq!(card.position, (1, 6, 463));
        assert_eq!(card.size, (324, 106));
        assert_eq!(card.radius, 36);
        assert_eq!(card.flags & (2 | 16 | 0x4000), 2);
        assert_eq!(card.parent, title.parent);
        assert!(s.nodes[card.parent - 1].scroll_dir == 0xc);
        assert!(
            s.nodes
                .iter()
                .any(|n| n.parent == card.parent && n.position == (1, 0, 569) && n.size == (1, 20)),
            "scroll range must retain the design's trailing space"
        );
        card.event
    };
    let action: unsafe extern "C" fn(*mut c_void) = unsafe { core::mem::transmute(action) };
    let navigations = NAVIGATION.lock().unwrap().len();
    unsafe {
        action(core::ptr::null_mut());
        action(1usize as *mut c_void);
    }
    assert_eq!(NAVIGATION.lock().unwrap().len(), navigations);
    unsafe {
        action(7usize as *mut c_void);
    }
    assert_eq!(NAVIGATION.lock().unwrap().last(), Some(&0x00c80003));
    unsafe {
        homepage::pause();
    }
    assert_eq!(active_timers(), 0);
    TIME.fetch_add(60, Ordering::SeqCst);
    unsafe {
        homepage::resume();
        homepage::resume();
    }
    assert_eq!(active_timers(), 2, "resume must not multiply timers");
    assert!(text_is_visible("09:29"));
    let stale: Vec<_> = STATE
        .lock()
        .unwrap()
        .timers
        .iter()
        .map(|t| t.callback)
        .collect();
    unsafe {
        homepage::unmount();
    }
    assert_eq!(active_timers(), 0);
    let writes = {
        let mut s = STATE.lock().unwrap();
        for n in &mut s.nodes {
            n.dead = true;
        }
        s.writes
    };
    for callback in stale {
        unsafe {
            callback(core::ptr::null_mut());
        }
    }
    assert_eq!(STATE.lock().unwrap().writes, writes);
    unsafe {
        homepage::resume();
    }
    assert_eq!(active_timers(), 0);

    // A missing CPU label must not disable otherwise live memory/storage.
    FAIL_CPU_LABEL.store(true, Ordering::SeqCst);
    unsafe {
        homepage::mount(node("new-root"));
    }
    assert_eq!(active_timers(), 2);
    assert!(!text_is_visible("67.5%"));
    assert!(text_is_visible("2.0M/8.0M"));
    assert!(text_is_visible("48.0M/128.0M"));
    unsafe {
        homepage::unmount();
    }
    assert_eq!(active_timers(), 0);
}

fn reset() {
    *STATE.lock().unwrap() = State {
        nodes: Vec::new(),
        timers: Vec::new(),
        files: Vec::new(),
        backs: 0,
        writes: 0,
    };
    NAVIGATION.lock().unwrap().clear();
    TIME.store(91680, Ordering::SeqCst);
    PROPERTY_FAIL.store(false, Ordering::SeqCst);
    FAIL_CPU_LABEL.store(false, Ordering::SeqCst);
}

#[test]
fn tools_page_hides_missing_features_and_preserves_return_and_clock_lifetime() {
    let _lock = TEST_LOCK.lock().unwrap();
    reset();
    let mut tools = app::FirmwarePageDescriptor {
        page_id: core_pages::TOOLS_ID,
    };
    let tools_ptr = core::ptr::from_mut(&mut tools).cast();
    let root = node("tools-root");
    core_pages::on_create(tools_ptr, root, core::ptr::null_mut());
    core_pages::on_resume(tools_ptr);
    let count = STATE.lock().unwrap().nodes.len();
    core_pages::on_resume(tools_ptr);
    assert_eq!(
        STATE.lock().unwrap().nodes.len(),
        count,
        "resume duplicated tool cards"
    );
    assert_eq!(active_timers(), 1);
    assert!(
        text_is_visible("更多")
            && text_is_visible("工具")
            && text_is_visible("暂无已启用功能")
            && text_is_visible("09:28")
    );
    assert!(!text_is_visible("文件管理"));
    assert!(!text_is_visible("关于"));
    let (back, stale, timer) = {
        let s = STATE.lock().unwrap();
        let title = s.nodes.iter().find(|n| n.text == "更多").unwrap();
        assert_eq!(title.parent, root as usize);
        assert_eq!(title.position, (2, 0, 35));
        let empty = s.nodes.iter().find(|n| n.text == "暂无已启用功能").unwrap();
        assert_eq!(s.nodes[empty.parent - 1].parent, root as usize);
        assert_eq!(s.nodes[empty.parent - 1].scroll_dir, 0xc);
        let section = s.nodes.iter().find(|n| n.text == "工具").unwrap();
        assert_eq!(
            section.parent, empty.parent,
            "section and message must scroll together"
        );
        assert_eq!(section.position, (1, 20, 86));
        assert!(
            section.position.2 + 42 <= empty.position.2,
            "section overlaps empty-state message"
        );
        let back = s
            .nodes
            .iter()
            .find(|n| n.parent == root as usize && n.event != 0 && n.position == (1, 6, 6))
            .unwrap()
            .event;
        (back, s.timers[0].callback, 1001usize as *mut c_void)
    };
    let back: unsafe extern "C" fn(*mut c_void) = unsafe { core::mem::transmute(back) };
    unsafe {
        back(7usize as *mut c_void);
    }
    assert_eq!(STATE.lock().unwrap().backs, 1);
    core_pages::on_pause(tools_ptr);
    assert_eq!(active_timers(), 0);
    let before = STATE.lock().unwrap().writes;
    unsafe {
        stale(timer);
    }
    assert_eq!(STATE.lock().unwrap().writes, before);

    let mut settings = app::FirmwarePageDescriptor {
        page_id: core_pages::SETTINGS_ID,
    };
    let settings_ptr = core::ptr::from_mut(&mut settings).cast();
    core_pages::on_create(settings_ptr, node("settings-root"), core::ptr::null_mut());
    core_pages::on_resume(settings_ptr);
    assert_eq!(active_timers(), 1);
    core_pages::on_destroy(tools_ptr);
    assert_eq!(
        active_timers(),
        1,
        "tools destruction stopped the Core More clock"
    );
    let before = STATE.lock().unwrap().writes;
    unsafe {
        stale(timer);
    }
    core_pages::on_resume(tools_ptr);
    assert_eq!(STATE.lock().unwrap().writes, before);
    core_pages::on_destroy(settings_ptr);
    assert_eq!(active_timers(), 0);
}

#[test]
fn core_settings_about_use_native_components_real_metadata_and_independent_lifetimes() {
    let _lock = TEST_LOCK.lock().unwrap();
    reset();
    let mut settings = app::FirmwarePageDescriptor { page_id: 1 };
    let mut about = app::FirmwarePageDescriptor { page_id: 2 };
    let settings_ptr = core::ptr::from_mut(&mut settings).cast();
    let about_ptr = core::ptr::from_mut(&mut about).cast();
    core_pages::on_create(settings_ptr, node("settings-root"), core::ptr::null_mut());
    core_pages::on_resume(settings_ptr);
    core_pages::on_resume(settings_ptr);
    assert_eq!(active_timers(), 1);
    assert!(text_is_visible("更多") && text_is_visible("关于") && text_is_visible("09:28"));
    assert!(!text_is_visible("ChaosConnect") && !text_is_visible("应用图标"));
    let item = {
        let s = STATE.lock().unwrap();
        let cards: Vec<_> = s.nodes.iter().filter(|n| n.radius == 36).collect();
        assert_eq!(cards.len(), 1, "unrequested setting cards must be absent");
        assert_eq!(cards[0].position, (1, 6, 86));
        assert_eq!(cards[0].size, (324, 112));
        assert!(cards[0].flat);
        cards[0].event
    };
    let click: unsafe extern "C" fn(*mut c_void) = unsafe { core::mem::transmute(item) };
    unsafe {
        click(core::ptr::null_mut());
        click(1usize as *mut c_void);
        click(7usize as *mut c_void);
    }
    assert_eq!(*NAVIGATION.lock().unwrap(), [0x00c80002]);
    core_pages::on_pause(settings_ptr);
    assert_eq!(active_timers(), 0);
    core_pages::on_create(about_ptr, node("about-root"), core::ptr::null_mut());
    core_pages::on_resume(about_ptr);
    core_pages::on_resume(about_ptr);
    assert_eq!(active_timers(), 1);
    let package_version = env!("CARGO_PKG_VERSION");
    for text in [
        "Chaos Core",
        package_version,
        "编译时间",
        "2025-01-01 08:00",
        "运行设备",
        "Xiaomi Smart Band 10 Pro Ceramic",
        "固件版本",
        "3.101.043",
        "参与开发的人员",
        "@IKUN_CXKPRO",
        "@文华逸洋",
        "@谦虚的海鸥",
        "@lhy",
        "@无源流沙",
    ] {
        assert!(text_is_visible(text), "missing About runtime text: {text}");
    }
    assert!(!text_is_visible("V0.0.0") && !text_is_visible("2026-01-01"));
    {
        let s = STATE.lock().unwrap();
        let brand = s.nodes.iter().find(|n| n.text == "Chaos Core").unwrap();
        assert_eq!(s.nodes[brand.parent - 1].size, (324, 221));
        let model = s
            .nodes
            .iter()
            .find(|n| n.text == "Xiaomi Smart Band\n10 Pro Ceramic")
            .unwrap();
        assert_eq!(
            model.size,
            (284, 74),
            "model must occupy exactly two body lines"
        );
        assert_eq!(model.text, "Xiaomi Smart Band\n10 Pro Ceramic");
        let card = &s.nodes[model.parent - 1];
        assert_eq!(card.size.1, model.size.1 + 81);
        assert!(s
            .nodes
            .iter()
            .any(|n| n.style == generated_symbols::SYMBOLS.style_misans_medium_32));
        assert!(s
            .nodes
            .iter()
            .any(|n| n.style == generated_symbols::SYMBOLS.style_misans_medium_40));
        let scrollers: Vec<_> = s.nodes.iter().filter(|n| n.scroll_dir == 0xc).collect();
        assert_eq!(scrollers.len(), 2);
        assert!(scrollers.iter().all(|n| n.size == (336, 480)));
        assert!(s
            .nodes
            .iter()
            .filter(|n| n.radius == 36)
            .all(|n| n.flags & 16 == 0));
    }
    let (stale, timer) = {
        let s = STATE.lock().unwrap();
        let index = s.timers.len() - 1;
        (s.timers[index].callback, (1001 + index) as *mut c_void)
    };
    core_pages::on_pause(about_ptr);
    core_pages::on_resume(settings_ptr);
    assert_eq!(active_timers(), 1);
    TIME.fetch_add(60, Ordering::SeqCst);
    core_pages::on_resume(settings_ptr);
    assert!(text_is_visible("09:29"));
    core_pages::on_destroy(about_ptr);
    core_pages::on_destroy(settings_ptr);
    assert_eq!(active_timers(), 0);
    let before = STATE.lock().unwrap().writes;
    unsafe {
        stale(timer);
    }
    core_pages::on_resume(about_ptr);
    assert_eq!(
        STATE.lock().unwrap().writes,
        before,
        "destroyed page received late writes"
    );
    // Property errors never replace live values with the design's sample data.
    PROPERTY_FAIL.store(true, Ordering::SeqCst);
    core_pages::on_create(about_ptr, node("new-about-root"), core::ptr::null_mut());
    core_pages::on_resume(about_ptr);
    assert!(text_is_visible("读取失败"));
    core_pages::on_destroy(about_ptr);
    assert_eq!(active_timers(), 0);
}

#[test]
fn agreement_requires_the_end_and_a_successful_explicit_save() {
    let _guard = TEST_LOCK.lock().unwrap();
    reset();
    fn dispatch(id: usize, code: usize) {
        let handler = STATE.lock().unwrap().nodes[id - 1].event;
        assert_ne!(handler, 0);
        TARGET.store(id as i64, Ordering::Relaxed);
        let cb: unsafe extern "C" fn(*mut c_void) = unsafe { core::mem::transmute(handler) };
        unsafe { cb(code as _) };
    }
    fn card(title: &str) -> usize {
        STATE
            .lock()
            .unwrap()
            .nodes
            .iter()
            .find(|n| n.text == title)
            .unwrap()
            .parent
    }
    let list = node("agreement");
    unsafe { agreement::render(list, true) };
    for line in agreement::TEXT.lines() {
        assert!(text_is_visible(line), "{line}");
    }
    let accept = card("请滑至底部");
    assert_eq!(STATE.lock().unwrap().nodes[accept - 1].flags & 2, 0);
    REMAINING.store(80, Ordering::Relaxed);
    dispatch(list as usize, 12);
    dispatch(accept, 7);
    agreement::flush(
        || panic!("accepted early"),
        || panic!("unexpected withdrawal"),
    );
    assert!(!agreement::accepted());
    dispatch(card("不同意并退出"), 7);
    assert_eq!(STATE.lock().unwrap().backs, 1);
    assert!(!agreement::accepted());
    REMAINING.store(0, Ordering::Relaxed);
    dispatch(list as usize, 12);
    assert!(text_is_visible("已阅读并同意"));
    assert_ne!(STATE.lock().unwrap().nodes[accept - 1].flags & 2, 0);
    assert!(!agreement::accepted());
    dispatch(accept, 7);
    assert!(!agreement::accepted());
    agreement::flush(|| false, || panic!("unexpected withdrawal"));
    unsafe { agreement::refresh() };
    assert!(text_is_visible("保存失败，重试"));
    assert!(!agreement::accepted());
    dispatch(accept, 7);
    agreement::flush(|| true, || panic!("unexpected withdrawal"));
    assert!(agreement::accepted());
    unsafe { agreement::reset() };
    reset();
    unsafe { agreement::render(node("review"), false) };
    assert!(agreement::TEXT.lines().all(text_is_visible));
    assert!(!text_is_visible("已阅读并同意"));
    let revoke = card("撤回同意");
    let confirm = card("返回");
    dispatch(revoke, 7);
    assert!(text_is_visible("确认撤回并退出"));
    assert!(agreement::accepted() && !agreement::pending());
    dispatch(revoke, 7);
    assert!(text_is_visible("撤回同意"));
    agreement::flush(|| panic!(), || panic!("cancelled"));
    dispatch(revoke, 7);
    unsafe {
        agreement::cancel_confirmation();
        agreement::refresh_review();
    }
    assert!(text_is_visible("撤回同意"));
    dispatch(revoke, 7);
    dispatch(confirm, 7);
    assert!(agreement::pending() && !agreement::required());
    dispatch(confirm, 7);
    agreement::flush(|| panic!("unexpected save"), || false);
    unsafe { agreement::refresh_review() };
    assert!(agreement::accepted() && text_is_visible("撤回失败，重试"));
    dispatch(revoke, 7);
    dispatch(confirm, 7);
    agreement::flush(|| panic!(), || true);
    assert!(!agreement::accepted() && agreement::pending() && agreement::stopping());
    assert!(!agreement::required());
    unsafe { agreement::refresh_review() };
    assert!(text_is_visible("正在停用模块…"));
    agreement::flush(|| panic!(), || panic!("already removed"));
    agreement::stopped();
    assert!(agreement::required() && !agreement::accepted() && !agreement::pending());
    agreement::flush(|| panic!(), || panic!("duplicate withdrawal"));
    unsafe { agreement::reset() };
    reset();
    unsafe { agreement::render(node("reopened"), true) };
    let accept = card("请滑至底部");
    dispatch(accept, 7);
    assert!(agreement::required());
    unsafe { agreement::reset() };
}
