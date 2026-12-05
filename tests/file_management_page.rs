use std::ffi::{c_void, CStr};
use std::sync::Mutex;

use chaos_sdk::{DirectoryEntry, IdentityField, NO_SPACE};
use chaos_ui::{Backend, OverlayBackend, PluginUi};

#[path = "../core/src/modules.rs"]
mod modules;

type Click = unsafe extern "C" fn(*mut c_void);

struct Screen {
    text: Vec<String>,
    buttons: Vec<Click>,
    file_count: u32,
    reads: Vec<u32>,
    read_error: bool,
}

static SCREEN: Mutex<Screen> = Mutex::new(Screen {
    text: Vec::new(),
    buttons: Vec::new(),
    file_count: 9,
    reads: Vec::new(),
    read_error: false,
});

fn identity(_: IdentityField, _: &mut [u8]) -> Result<usize, i32> {
    Err(NO_SPACE)
}

fn directory(offset: u32, rows: &mut [DirectoryEntry]) -> Result<usize, i32> {
    let mut screen = SCREEN.lock().unwrap();
    screen.reads.push(offset);
    if screen.read_error {
        return Err(-5);
    }
    let count = (screen.file_count.saturating_sub(offset) as usize).min(rows.len());
    for (index, row) in rows.iter_mut().take(count).enumerate() {
        *row = DirectoryEntry::EMPTY;
        row.kind = chaos_sdk::ENTRY_FILE;
        let name = format!("file-{:02}", offset + index as u32 + 1);
        row.name[..name.len()].copy_from_slice(name.as_bytes());
    }
    Ok(count)
}

unsafe extern "C" fn page_directory(offset: u32, rows: *mut DirectoryEntry, max: u32) -> i32 {
    match directory(offset, unsafe {
        core::slice::from_raw_parts_mut(rows, max as usize)
    }) {
        Ok(count) => count as i32,
        Err(status) => status,
    }
}

unsafe extern "C" fn object(_: *mut c_void) -> *mut c_void {
    let mut screen = SCREEN.lock().unwrap();
    screen.text.push(String::new());
    screen.text.len() as *mut c_void
}
unsafe extern "C" fn text(label: *mut c_void, value: *const u8) {
    let value = unsafe { CStr::from_ptr(value.cast()) }.to_str().unwrap();
    SCREEN.lock().unwrap().text[label as usize - 1] = value.to_owned();
}
unsafe extern "C" fn click(_: *mut c_void, callback: Click) {
    SCREEN.lock().unwrap().buttons.push(callback);
}

unsafe extern "C" fn noop_object(_: *mut c_void) {}
unsafe extern "C" fn noop_u32(_: *mut c_void, _: u32) {}
unsafe extern "C" fn noop_i32(_: *mut c_void, _: i32) {}
unsafe extern "C" fn noop_size(_: *mut c_void, _: i32, _: i32) {}
unsafe extern "C" fn noop_align(_: *mut c_void, _: u32, _: i32, _: i32) {}
unsafe extern "C" fn overlay_text(
    parent: *mut c_void,
    _: *const u8,
    _: i32,
    _: u8,
    _: u32,
    _: i32,
    _: i32,
) -> *mut c_void {
    unsafe { object(parent) }
}
unsafe extern "C" fn overlay_hit(
    parent: *mut c_void,
    _: i32,
    _: i32,
    _: i32,
    _: i32,
    _: Click,
) -> *mut c_void {
    unsafe { object(parent) }
}
unsafe extern "C" fn overlay_progress(
    parent: *mut c_void,
    _: i32,
    _: i32,
    _: i32,
    _: i32,
) -> *mut c_void {
    unsafe { object(parent) }
}

static DRAWING: PluginUi = PluginUi::new(
    Backend {
        label_create: object,
        label_set_text: text,
        object_create: object,
        object_set_size: noop_size,
        object_align: noop_align,
        object_add_flag: noop_u32,
        object_clear_flag: noop_u32,
        object_flatten: noop_object,
        object_set_bg: noop_u32,
        object_set_radius: noop_i32,
        label_set_color: noop_u32,
        label_set_font_size: noop_i32,
        object_on_click: click,
    },
    OverlayBackend {
        text_create: overlay_text,
        text_set: text,
        hit_create: overlay_hit,
        progress_create: overlay_progress,
        progress_set: noop_u32,
    },
    noop_object,
    noop_object,
);

fn visible(text: &str) -> bool {
    SCREEN
        .lock()
        .unwrap()
        .text
        .iter()
        .any(|value| value == text)
}

#[test]
fn actual_module_renders_and_updates_pages_until_close() {
    let mut registry = modules::Registry::<1>::with_directory(identity, directory)
        .with_page_directory(page_directory);
    let descriptor = &file_management::CHAOS_MODULE_DESCRIPTOR;
    unsafe { registry.register("file_management", descriptor) }.unwrap();
    assert_eq!(registry.set_enabled("file_management", true), Ok(true));
    let page = registry.active_page("file_management").unwrap();
    let root = core::ptr::dangling_mut();
    assert_eq!(
        unsafe { (page.render)(core::ptr::addr_of!(DRAWING).cast(), root) },
        0
    );
    assert!(visible("/data  1"));
    assert!(visible("文件  file-08"));
    assert!(!visible("文件  file-09"));

    let [previous, refresh, next]: [Click; 3] =
        SCREEN.lock().unwrap().buttons.clone().try_into().unwrap();
    unsafe { next(root) };
    assert!(visible("/data  2"));
    assert!(visible("文件  file-09"));
    assert!(!visible("文件  file-08"));
    let reads = SCREEN.lock().unwrap().reads.len();
    unsafe { next(root) };
    assert_eq!(SCREEN.lock().unwrap().reads.len(), reads);

    unsafe { previous(root) };
    assert!(visible("/data  1"));
    SCREEN.lock().unwrap().read_error = true;
    unsafe { refresh(root) };
    assert!(visible("读取失败，请刷新"));
    assert!(visible("文件  file-08"));

    {
        let mut screen = SCREEN.lock().unwrap();
        screen.read_error = false;
        screen.file_count = 0;
    }
    unsafe { refresh(root) };
    assert!(visible("/data · 空目录"));
    assert!(!visible("文件  file-08"));

    unsafe { (page.close)() };
    let reads = SCREEN.lock().unwrap().reads.len();
    unsafe { refresh(root) };
    assert_eq!(SCREEN.lock().unwrap().reads.len(), reads);
    assert_eq!(registry.set_enabled("file_management", false), Ok(true));
    assert!(registry.active_page("file_management").is_none());
}
