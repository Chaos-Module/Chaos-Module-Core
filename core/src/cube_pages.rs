//! Present approved Cube modules inside the native Chaos Tools activity.

use crate::{components, cube_intake::COUNT, cube_runtime, platform, ui};
use chaos_sdk::{DirectoryEntry, DATA_RELATIVE_PATH_BYTES};
use core::{ffi::c_void, mem, ptr, slice, str};

const BACK_ICON: &[u8] = concat!(env!("CHAOS_ASSET_DIR"), "/nav_back.bin\0").as_bytes();
const PAGE_DEPTH: usize = 8;
const ROWS: usize = 64;
const TEXT_LIMIT: usize = 2048;
const DIRECTORY_ROWS: u32 = 9;
const PREVIEW_BYTES: u32 = 2049;
const ROW_INFO: u32 = 1;
const ROW_LINK: u32 = 2;
const ROW_SWITCH: u32 = 4;
const ROW_CHECKED: u32 = 8;
const ROW_RADIO: u32 = 16;
const ROW_TEXT: u32 = 32;
const ROW_WRAP: u32 = 64;
const ROW_MARQUEE: u32 = 128;
const ROW_FLAGS: u32 =
    ROW_INFO | ROW_LINK | ROW_SWITCH | ROW_CHECKED | ROW_RADIO | ROW_TEXT | ROW_WRAP | ROW_MARQUEE;

// These values belong to the firmware's UI owner. Host callbacks check the
// calling task before accessing them and are accepted only during an event.
static mut ROOT: *mut c_void = ptr::null_mut();
static mut SURFACE: *mut c_void = ptr::null_mut();
static mut CLOCK: *mut c_void = ptr::null_mut();
static mut VISIBLE: bool = false;
static mut DIRTY: bool = false;
static mut SELECTED: Option<usize> = None;
static mut STACK: [u32; PAGE_DEPTH] = [0; PAGE_DEPTH];
static mut DEPTH: usize = 0;
static mut EVENT: Option<(u32, u32)> = None;
static mut NEXT_PAGE: Option<u32> = None;
static mut REDRAW: bool = false;
static mut RENDER: Option<Render> = None;
static mut ACTIONS: [Option<u16>; ROWS] = [None; ROWS];

struct Render {
    owner: u32,
    content: *mut c_void,
    directory: bool,
    file_actions: bool,
    keyboard_shown: bool,
    count: usize,
    y: i32,
}

#[repr(C)]
struct UiV1 {
    size: u32,
    abi: u32,
    owner: u32,
    parent: u32,
    row: unsafe extern "C" fn(u32, *const u8, *const u8, u32, u32) -> u32,
}

#[repr(C)]
struct FileUiV1 {
    ui: UiV1,
    read_directory: unsafe extern "C" fn(u32, *const u8, u32, u32, *mut DirectoryEntry, u32) -> i32,
    read_preview: unsafe extern "C" fn(u32, *const u8, u32, *mut u8, u32) -> i32,
}

#[repr(C)]
struct FileActionsUiV1 {
    files: FileUiV1,
    can_remove: unsafe extern "C" fn(u32, *const u8, u32, u32) -> i32,
    remove: unsafe extern "C" fn(u32, *const u8, u32, u32) -> i32,
    remove_result: extern "C" fn(u32) -> i32,
}

#[repr(C)]
struct CreateDirectoryUiV1 {
    actions: FileActionsUiV1,
    can_create_in: unsafe extern "C" fn(u32, *const u8, u32) -> i32,
    create_directory: unsafe extern "C" fn(u32, *const u8, u32) -> i32,
}

#[repr(C)]
struct NameInputUiV1 {
    directory: CreateDirectoryUiV1,
    keyboard: unsafe extern "C" fn(u32, u32, u32, u32, u32) -> i32,
}

#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(mem::size_of::<UiV1>() == 20);
    assert!(mem::size_of::<FileUiV1>() == 28);
    assert!(mem::size_of::<FileActionsUiV1>() == 40);
    assert!(mem::size_of::<CreateDirectoryUiV1>() == 48);
    assert!(mem::size_of::<NameInputUiV1>() == 52);
    assert!(mem::size_of::<DirectoryEntry>() == 98);
};

pub(crate) unsafe fn create(root: *mut c_void) {
    ROOT = root;
    SURFACE = ptr::null_mut();
    CLOCK = ptr::null_mut();
    SELECTED = None;
    VISIBLE = false;
    DIRTY = true;
}

pub(crate) unsafe fn resume() {
    VISIBLE = true;
    repaint();
}

pub(crate) unsafe fn pause() {
    VISIBLE = false;
}

pub(crate) unsafe fn destroy() {
    create(ptr::null_mut());
}

pub(crate) unsafe fn mark_changed(index: usize) {
    if SELECTED == Some(index) && cube_runtime::active(index).is_none() {
        SELECTED = None;
    }
    DIRTY = true;
}

pub(crate) unsafe fn clock() {
    if !CLOCK.is_null() {
        let mut text = *b"--:--\0";
        ui::format_clock(&mut text);
        platform::lvx_label_set_text(CLOCK, text.as_ptr());
    }
}

pub(crate) unsafe fn repaint() {
    if !VISIBLE || ROOT.is_null() {
        return;
    }
    let page = SELECTED.and_then(active_pages);
    DIRTY |= page.is_some_and(|(_, owner)| crate::cube_file_actions::notify(owner));
    if !DIRTY {
        return;
    }
    DIRTY = false;
    CLOCK = ptr::null_mut();
    if !SURFACE.is_null() {
        platform::lvx_object_delete(SURFACE);
    }
    let b = components::backend();
    SURFACE = chaos_ui::page_surface(&b, ROOT);
    if SURFACE.is_null() {
        return;
    }
    let number = STACK[DEPTH];
    let title = match page {
        Some((resident, _)) => text((resident.title)(number), 128).unwrap_or("功能\0".as_bytes()),
        None => "更多\0".as_bytes(),
    };
    // Keep the same fixed header and scrolling surface as the core pages.
    ui::add_image(SURFACE, BACK_ICON, 6, 6);
    CLOCK = chaos_ui::titled_header(&b, &ui::overlay_backend(), SURFACE, title, back).clock;
    clock();
    let content = chaos_ui::page_content(&b, SURFACE);
    if content.is_null() {
        return;
    }
    platform::lv_obj_set_scroll_dir(content, platform::LV_DIR_VER);
    platform::lv_obj_set_scrollbar_mode(content, platform::LV_SCROLLBAR_MODE_OFF);

    if let Some((resident, owner)) = page {
        ACTIONS = [None; ROWS];
        RENDER = Some(Render {
            owner,
            content,
            directory: resident.directory,
            file_actions: resident.file_actions,
            keyboard_shown: false,
            count: 0,
            y: 6,
        });
        let size = if resident.file_actions {
            mem::size_of::<NameInputUiV1>()
        } else if resident.directory {
            mem::size_of::<FileUiV1>()
        } else {
            mem::size_of::<UiV1>()
        };
        let api = NameInputUiV1 {
            directory: CreateDirectoryUiV1 {
                actions: FileActionsUiV1 {
                    files: FileUiV1 {
                        ui: UiV1 {
                            size: size as u32,
                            abi: 1,
                            owner,
                            parent: content as u32,
                            row,
                        },
                        read_directory,
                        read_preview,
                    },
                    can_remove,
                    remove,
                    remove_result,
                },
                can_create_in,
                create_directory,
            },
            keyboard: name_keyboard,
        };
        let status = (resident.render)(number, ptr::addr_of!(api).cast());
        let frame = ptr::replace(ptr::addr_of_mut!(RENDER), None).unwrap();
        let mut y = frame.y;
        if status != 0 {
            chaos_ui::section_heading(&b, content, y, "页面读取失败\0".as_bytes());
            y += 48;
        }
        chaos_ui::list_spacer(&b, content, y, 20);
    } else {
        chaos_ui::section_heading(&b, content, 6, "工具\0".as_bytes());
        let mut y = 56;
        for (index, callback) in CLICK.iter().copied().take(COUNT).enumerate() {
            if let Some((module, _)) = active_pages(index) {
                let title = text((module.title)(0), 128).unwrap_or("功能\0".as_bytes());
                chaos_ui::action_card(&b, content, y, title, Some(callback));
                y += 114;
            }
        }
        if y == 56 {
            chaos_ui::label(
                &b,
                content,
                chaos_ui::LabelSpec {
                    text: "暂无已启用功能\0".as_bytes(),
                    x: 20,
                    y,
                    ..Default::default()
                },
            );
            y += 44;
        }
        chaos_ui::list_spacer(&b, content, y, 20);
    }
}

unsafe extern "C" fn back(event: *mut c_void) {
    if !clicked(event) {
        return;
    }
    if matches!(SELECTED, None) {
        ui::back_clicked(event);
        return;
    }
    if DEPTH == 0 {
        SELECTED = None;
    } else {
        DEPTH -= 1;
    }
    DIRTY = true;
}

unsafe fn clicked(event: *mut c_void) -> bool {
    VISIBLE && !event.is_null() && platform::lv_event_get_code(event) == 7
}

unsafe extern "C" fn click<const INDEX: usize>(event: *mut c_void) {
    dispatch_click(INDEX, event);
}

fn active_pages(index: usize) -> Option<(crate::cube_abi::Pages, u32)> {
    let (module, owner) = unsafe { cube_runtime::active(index) }?;
    Some((module.pages?, owner))
}

#[inline(never)]
unsafe fn dispatch_click(action_index: usize, event: *mut c_void) {
    if !clicked(event) || DIRTY {
        return;
    }
    let Some(index) = SELECTED else {
        if active_pages(action_index).is_some() {
            SELECTED = Some(action_index);
            STACK[0] = 0;
            DEPTH = 0;
            DIRTY = true;
        }
        return;
    };
    if action_index >= ROWS {
        return;
    }
    if let (Some((module, owner)), Some(action)) =
        (active_pages(index), ACTIONS[action_index])
    {
        EVENT = Some((owner, module.count));
        NEXT_PAGE = None;
        REDRAW = false;
        let result = (module.event)(STACK[DEPTH], u32::from(action));
        EVENT = None;
        if result == 0 {
            if let Some(page) = NEXT_PAGE {
                DEPTH += 1;
                STACK[DEPTH] = page;
                DIRTY = true;
            }
            DIRTY |= REDRAW;
        }
    }
}

macro_rules! callbacks {
    ($($index:literal),+ $(,)?) => { [$(click::<$index>),+] };
}

const CLICK: [unsafe extern "C" fn(*mut c_void); 64] = callbacks!(
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
    26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49,
    50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63,
);

pub(crate) unsafe fn request_page(owner: u32, page: u32) -> i32 {
    if !matches!(EVENT, Some((current, count)) if current == owner && page < count)
        || DEPTH + 1 >= PAGE_DEPTH
        || matches!(NEXT_PAGE, Some(_))
    {
        return -22;
    }
    NEXT_PAGE = Some(page);
    0
}

pub(crate) unsafe fn request_redraw(owner: u32) {
    if matches!(EVENT, Some((current, _)) if current == owner) {
        REDRAW = true;
    }
}

/// Cube supplies NUL-terminated strings valid for the duration of a callback.
unsafe fn text<'a>(value: *const u8, limit: usize) -> Option<&'a [u8]> {
    if value.is_null() {
        return None;
    }
    for index in 0..=limit {
        if value.add(index).read() == 0 {
            let bytes = slice::from_raw_parts(value, index + 1);
            str::from_utf8(bytes).ok()?;
            return Some(bytes);
        }
    }
    None
}

unsafe extern "C" fn row(
    parent: u32,
    title: *const u8,
    subtitle: *const u8,
    action: u32,
    flags: u32,
) -> u32 {
    if !cube_runtime::is_ui_owner() || action > u16::MAX as u32 {
        return 0;
    }
    let Some(frame) = (&mut *ptr::addr_of_mut!(RENDER)).as_mut() else {
        return 0;
    };
    if frame.content as u32 != parent || frame.count == ROWS || flags & !ROW_FLAGS != 0 {
        return 0;
    }
    let Some(title) = text(title, TEXT_LIMIT) else {
        return 0;
    };
    let b = components::backend();
    let button = if flags & (ROW_INFO | ROW_TEXT) == 0 {
        Some(CLICK[frame.count])
    } else {
        None
    };
    let surface = if flags & ROW_TEXT != 0 {
        draw_text(&b, frame, title)
    } else if flags & ROW_RADIO != 0 {
        let surface = chaos_ui::radio_card(
            &b,
            frame.content,
            frame.y,
            title,
            flags & ROW_CHECKED != 0,
            button,
        );
        frame.y += chaos_ui::RADIO_CARD_STEP;
        surface
    } else if flags & ROW_SWITCH != 0 {
        let surface = chaos_ui::toggle_card(
            &b,
            frame.content,
            frame.y,
            title,
            flags & ROW_CHECKED != 0,
            button,
        )
        .surface;
        frame.y += 114;
        surface
    } else if let Some(value) = text(subtitle, chaos_ui::INFO_CARD_TEXT_BYTES) {
        let spec = chaos_ui::InfoCardSpec {
            y: frame.y,
            title,
            value,
        };
        let Some((card, height)) = chaos_ui::wrapping_info_card(&b, frame.content, spec, button)
        else {
            return 0;
        };
        frame.y += height + 8;
        card.surface
    } else {
        let surface = chaos_ui::action_card(&b, frame.content, frame.y, title, button);
        frame.y += 114;
        surface
    };
    ACTIONS[frame.count] = button.map(|_| action as u16);
    frame.count += 1;
    surface as u32
}

unsafe extern "C" fn name_keyboard(
    owner: u32, parent: u32, layout: u32, action_base: u32, submit_enabled: u32,
) -> i32 {
    if !file_action_access(owner) {
        return -13;
    }
    let Some(frame) = (&mut *ptr::addr_of_mut!(RENDER)).as_mut() else {
        return -13;
    };
    let layout = match layout {
        0 => chaos_ui::KeyLayout::Lower,
        1 => chaos_ui::KeyLayout::Upper,
        2 => chaos_ui::KeyLayout::Symbols,
        _ => return -22,
    };
    if frame.content as u32 != parent
        || action_base == 0
        || action_base > u32::from(u16::MAX - chaos_ui::KEYBOARD_SUBMIT)
        || submit_enabled > 1
    {
        return -22;
    }
    if frame.keyboard_shown || frame.count > ROWS - 31 {
        return -28;
    }
    frame.keyboard_shown = true;
    let height = chaos_ui::keyboard(&components::backend(), frame.content, frame.y, layout, |key| {
        if frame.count == ROWS || (key == chaos_ui::KEYBOARD_SUBMIT && submit_enabled == 0) {
            return None;
        }
        let index = frame.count;
        ACTIONS[index] = Some(action_base as u16 + key);
        frame.count += 1;
        Some(CLICK[index])
    });
    frame.y += height;
    0
}

unsafe fn draw_text(b: &chaos_ui::Backend, frame: &mut Render, title: &[u8]) -> *mut c_void {
    let Ok(mut remaining) = str::from_utf8(&title[..title.len() - 1]) else {
        return ptr::null_mut();
    };
    let mut first: *mut c_void = ptr::null_mut();
    let columns = if remaining.is_ascii() { 24 } else { 12 };
    while !remaining.is_empty() {
        let mut end = remaining.len().min(144);
        while !remaining.is_char_boundary(end) {
            end -= 1;
        }
        if end < remaining.len() {
            if let Some(newline) = remaining[..end].rfind('\n') {
                end = newline + 1;
            }
        }
        let mut chunk = [0u8; 145];
        chunk[..end].copy_from_slice(remaining[..end].as_bytes());
        if let Some(text) = chaos_ui::wrap_text(&chunk, columns) {
            let label = chaos_ui::label(
                b,
                frame.content,
                chaos_ui::LabelSpec {
                    text: text.as_bytes(),
                    size: 24,
                    x: 20,
                    y: frame.y,
                    ..Default::default()
                },
            );
            if first.is_null() {
                first = label;
            }
            frame.y += i32::from(text.lines) * 37;
        }
        remaining = &remaining[end..];
    }
    frame.y += 8;
    first
}

fn file_access(owner: u32) -> bool {
    cube_runtime::is_ui_owner()
        && unsafe {
            (&*ptr::addr_of!(RENDER))
                .as_ref()
                .is_some_and(|frame| frame.owner == owner && frame.directory)
        }
}

fn file_action_access(owner: u32) -> bool {
    cube_runtime::is_ui_owner()
        && unsafe {
            (&*ptr::addr_of!(RENDER)).as_ref().is_some_and(|frame| frame.owner == owner && frame.file_actions)
        }
}

unsafe extern "C" fn can_remove(owner: u32, path: *const u8, length: u32, kind: u32) -> i32 {
    if !file_action_access(owner) || path.is_null() || !(1..=DATA_RELATIVE_PATH_BYTES as u32).contains(&length) || kind > u8::MAX as u32 {
        return 0;
    }
    i32::from(platform::directory::can_remove_cube_entry(slice::from_raw_parts(path, length as usize), kind as u8))
}

unsafe extern "C" fn remove(owner: u32, path: *const u8, length: u32, kind: u32) -> i32 {
    if can_remove(owner, path, length, kind) != 1 {
        return -13;
    }
    crate::cube_file_actions::submit(
        owner,
        slice::from_raw_parts(path, length as usize),
        crate::cube_file_actions::Operation::Remove(kind as u8),
    )
}

unsafe extern "C" fn can_create_in(owner: u32, parent: *const u8, length: u32) -> i32 {
    if !file_action_access(owner) || length > DATA_RELATIVE_PATH_BYTES as u32 {
        return 0;
    }
    let parent = if length == 0 {
        &[]
    } else if parent.is_null() {
        return 0;
    } else {
        slice::from_raw_parts(parent, length as usize)
    };
    i32::from(platform::directory::can_create_cube_directory(parent))
}

unsafe extern "C" fn create_directory(owner: u32, path: *const u8, length: u32) -> i32 {
    if !file_action_access(owner) || path.is_null() || !(1..=DATA_RELATIVE_PATH_BYTES as u32).contains(&length) {
        return -13;
    }
    crate::cube_file_actions::submit(
        owner,
        slice::from_raw_parts(path, length as usize),
        crate::cube_file_actions::Operation::CreateDirectory,
    )
}

extern "C" fn remove_result(owner: u32) -> i32 {
    if !file_action_access(owner) {
        return -13;
    }
    crate::cube_file_actions::result(owner)
}

unsafe extern "C" fn read_directory(
    owner: u32,
    path: *const u8,
    length: u32,
    offset: u32,
    rows: *mut DirectoryEntry,
    count: u32,
) -> i32 {
    if !file_access(owner)
        || rows.is_null()
        || !(1..=DIRECTORY_ROWS).contains(&count)
        || length as usize > DATA_RELATIVE_PATH_BYTES
        || length != 0 && path.is_null()
    {
        return -22;
    }
    let path = if length == 0 {
        &[]
    } else {
        slice::from_raw_parts(path, length as usize)
    };
    // The C caller can provide uninitialized output storage.
    ptr::write_bytes(rows, 0, count as usize);
    let rows = slice::from_raw_parts_mut(rows, count as usize);
    platform::directory::read_cube_directory(path, offset, rows)
}

unsafe extern "C" fn read_preview(
    owner: u32,
    path: *const u8,
    length: u32,
    output: *mut u8,
    count: u32,
) -> i32 {
    if !file_access(owner)
        || path.is_null()
        || output.is_null()
        || !(1..=PREVIEW_BYTES).contains(&count)
        || !(1..=DATA_RELATIVE_PATH_BYTES as u32).contains(&length)
    {
        return -22;
    }
    let path = slice::from_raw_parts(path, length as usize);
    ptr::write_bytes(output, 0, count as usize);
    let output = slice::from_raw_parts_mut(output, count as usize);
    match platform::directory::read_cube_preview(path, output) {
        Ok(length) => length as i32,
        Err(error) => error,
    }
}
