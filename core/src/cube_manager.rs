//! Core-owned management of every package in this build's verified catalog.
use crate::{app, components, cube_intake, cube_pages, cube_runtime, platform, ui};
use core::{ffi::c_void, ptr};

pub const PAGE_ID: u16 = 4;
const BACK_ICON: &[u8] = concat!(env!("CHAOS_ASSET_DIR"), "/nav_back.bin\0").as_bytes();
static mut ROOT: *mut c_void = ptr::null_mut();
static mut SURFACE: *mut c_void = ptr::null_mut();
static mut CLOCK: *mut c_void = ptr::null_mut();
static mut TIMER: *mut c_void = ptr::null_mut();
static mut VISIBLE: bool = false;
static mut DIRTY: bool = true;
static mut SELECTED: Option<usize> = None;
static mut SNAPSHOT: [(u8, u8, u8, bool); cube_intake::COUNT] = [(0, 0, 0, false); cube_intake::COUNT];

unsafe fn clicked(event: *mut c_void) -> bool {
    VISIBLE && !event.is_null() && platform::lv_event_get_code(event) == 7
}

pub unsafe extern "C" fn open(event: *mut c_void) {
    if !event.is_null() && platform::lv_event_get_code(event) == 7 && app::registered() {
        SELECTED = None;
        DIRTY = true;
        platform::activity_page_goto((u32::from(app::app_id()) << 16) | u32::from(PAGE_ID), 0, 0, 0);
    }
}

unsafe extern "C" fn back(event: *mut c_void) {
    if !clicked(event) { return; }
    if ptr::replace(ptr::addr_of_mut!(SELECTED), None).is_some() { DIRTY = true; }
    else { ui::back_clicked(event); }
}

unsafe extern "C" fn select<const INDEX: usize>(event: *mut c_void) {
    if clicked(event) && INDEX < cube_intake::COUNT && matches!(SELECTED, None) {
        SELECTED = Some(INDEX);
        DIRTY = true;
    }
}

unsafe extern "C" fn toggle(event: *mut c_void) {
    if !clicked(event) { return; }
    if let Some(index) = SELECTED {
        let (_, _, command) = cube_intake::snapshot(index);
        if command == 0 && !busy(index) {
            cube_intake::set_enabled(index, cube_runtime::active(index).is_none());
        }
    }
}

unsafe extern "C" fn enter(event: *mut c_void) {
    if clicked(event) {
        if let Some(index) = SELECTED { cube_pages::open_module(index); }
    }
}

fn busy(index: usize) -> bool {
    let (state, _, command) = cube_intake::snapshot(index);
    command != 0 || state == 2 || state == 4
}

unsafe fn clock() {
    if !CLOCK.is_null() {
        let mut text = *b"--:--\0";
        ui::format_clock(&mut text);
        platform::lvx_label_set_text(CLOCK, text.as_ptr());
    }
}

unsafe extern "C" fn tick(timer: *mut c_void) {
    if VISIBLE && !timer.is_null() && TIMER == timer { clock(); }
}

pub(crate) unsafe fn repaint() {
    if !VISIBLE || ROOT.is_null() { return; }
    for index in 0..cube_intake::COUNT {
        let (state, result, command) = cube_intake::snapshot(index);
        let next = (state, result, command, cube_runtime::active(index).is_some());
        if SNAPSHOT[index] != next { SNAPSHOT[index] = next; DIRTY = true; }
    }
    if !DIRTY { return; }
    DIRTY = false;
    CLOCK = ptr::null_mut();
    if !SURFACE.is_null() { platform::lvx_object_delete(SURFACE); }
    let b = components::backend();
    SURFACE = chaos_ui::page_surface(&b, ROOT);
    if SURFACE.is_null() { DIRTY = true; return; }
    ui::add_image(SURFACE, BACK_ICON, 6, 6);
    CLOCK = chaos_ui::titled_header(&b, &ui::overlay_backend(), SURFACE, "插件管理\0".as_bytes(), back).clock;
    clock();
    let content = chaos_ui::page_content(&b, SURFACE);
    if content.is_null() { return; }
    platform::lv_obj_set_scroll_dir(content, platform::LV_DIR_VER);
    platform::lv_obj_set_scrollbar_mode(content, platform::LV_SCROLLBAR_MODE_OFF);
    let mut y = 6;
    if let Some(index) = SELECTED {
        let (name, version) = cube_intake::metadata(index).unwrap();
        let resident = cube_runtime::active(index);
        let active = resident.is_some();
        let has_page = resident.is_some_and(|(module, _)| module.pages.is_some());
        chaos_ui::toggle_card(&b, content, y, "开启\0".as_bytes(), active,
            if busy(index) { None } else { Some(toggle) });
        y += 114;
        let height = info(&b, content, y, name, version, None);
        y += height + 8;
        chaos_ui::action_card(&b, content, y, "进入插件页面\0".as_bytes(),
            if active && has_page && !busy(index) { Some(enter) } else { None });
        y += 114;
        let status = if active && !has_page && !busy(index) && cube_intake::snapshot(index).1 == 0 {
            "此插件没有独立页面\0".as_bytes()
        } else { cube_intake::status_text(index) };
        let text = chaos_ui::wrap_words(status, 19);
        chaos_ui::label(&b, content, chaos_ui::LabelSpec {
            text: text.as_ref().map(|t| t.as_bytes()).unwrap_or(status), x: 20, y, size: 24, ..Default::default()
        });
        y += 90;
    } else {
        for (index, callback) in OPEN.iter().copied().take(cube_intake::COUNT).enumerate() {
            let (name, _) = cube_intake::metadata(index).unwrap();
            y += info(&b, content, y, name, cube_intake::status_text(index), Some(callback)) + 8;
        }
        if cube_intake::COUNT == 0 {
            chaos_ui::label(&b, content, chaos_ui::LabelSpec {text: "此构建未包含插件\0".as_bytes(), x:20, y, ..Default::default()});
            y += 48;
        }
    }
    chaos_ui::list_spacer(&b, content, y, 20);
}

unsafe fn info(b: &chaos_ui::Backend, content: *mut c_void, y: i32, title: &[u8], value: &[u8], callback: Option<unsafe extern "C" fn(*mut c_void)>) -> i32 {
    chaos_ui::wrapping_info_card(b, content, chaos_ui::InfoCardSpec {y, title, value}, callback)
        .map(|(_, height)| height).unwrap_or(112)
}

pub extern "C" fn on_create(_: *mut c_void, root: *mut c_void, _: *mut c_void) -> i32 {
    unsafe { ROOT = root; SURFACE = ptr::null_mut(); CLOCK = ptr::null_mut(); DIRTY = true; } 0
}
pub extern "C" fn on_resume(_: *mut c_void) -> i32 {
    unsafe {
        VISIBLE = true; DIRTY = true; repaint();
        if TIMER.is_null() { TIMER = platform::lv_timer_create(tick, 1000, ptr::null_mut()); }
    } 0
}
pub extern "C" fn on_pause(_: *mut c_void) -> i32 {
    unsafe {
        VISIBLE = false;
        if !TIMER.is_null() { platform::lv_timer_del(TIMER); TIMER = ptr::null_mut(); }
    } 0
}
pub extern "C" fn on_destroy(page: *mut c_void) -> i32 {
    on_pause(page);
    unsafe { ROOT = ptr::null_mut(); SURFACE = ptr::null_mut(); CLOCK = ptr::null_mut(); } 0
}

macro_rules! callbacks { ($($index:literal),+ $(,)?) => { [$(select::<$index>),+] }; }
const OPEN: [unsafe extern "C" fn(*mut c_void); 64] = callbacks!(
    0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,
    32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,
);
