//! Present approved Cube modules inside the native Chaos Tools activity.

use crate::{components, cube_intake::COUNT, cube_runtime, platform, ui};
use chaos_sdk::{DirectoryEntry, DATA_RELATIVE_PATH_BYTES};
use core::{ffi::c_void, mem, ptr, slice, str};

const BACK_ICON: &[u8] = concat!(env!("CHAOS_ASSET_DIR"), "/nav_back.bin\0").as_bytes();
const PAGE_DEPTH: usize = 8;
const ROWS: usize = 32;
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
const ROW_HEADING:u32=256;
const ROW_PANEL:u32=512;
const ROW_GAP:u32=1024;
const ROW_FLAGS: u32 =
    ROW_INFO | ROW_LINK | ROW_SWITCH | ROW_CHECKED | ROW_RADIO | ROW_TEXT | ROW_WRAP | ROW_MARQUEE | ROW_HEADING | ROW_PANEL | ROW_GAP;

// These values belong to the firmware's UI owner. Host callbacks check the
// calling task before accessing them and are accepted only during an event.
static mut ROOT: *mut c_void = ptr::null_mut();
static mut SURFACE: *mut c_void = ptr::null_mut();
static mut CLOCK: *mut c_void = ptr::null_mut();
static mut VISIBLE: bool = false;
static mut DIRTY: bool = false;
static mut SELECTED: Option<usize> = None;
static mut FROM_MANAGER: bool = false;
static mut OPENING: Option<usize> = None;
static mut STACK: [u32; PAGE_DEPTH] = [0; PAGE_DEPTH];
static mut DEPTH: usize = 0;
static mut EVENT: Option<(u32, u32)> = None;
static mut NEXT_PAGE: Option<u32> = None;
static mut REDRAW: bool = false;
static mut RENDER: Option<Render> = None;
static mut ACTIONS: [Option<u16>; 96] = [None; 96];
#[derive(Clone,Copy)]
struct InputReturn {selected:Option<usize>,stack:[u32;PAGE_DEPTH],depth:usize}
static mut INPUT_RETURN:Option<InputReturn>=None;
static mut KEYBOARD_EDIT_PENDING:bool=false;
static mut KEYBOARD_SCROLL:chaos_ui::KeyboardScroll=chaos_ui::KeyboardScroll::new();
static mut IMAGE:Option<platform::file_image::Image>=None;
static mut CONFIRMATION:Option<Confirmation>=None;
static mut DELETE_PERMIT:Option<Confirmation>=None;
static mut NAVIGATE:Option<u32>=None;

#[derive(Clone,Copy)]
struct Confirmation {owner:u32,path:[u8;DATA_RELATIVE_PATH_BYTES],length:usize,action:u16,button:usize}

struct Render {
    owner: u32,
    content: *mut c_void,
    title: *mut c_void,
    directory: bool,
    count: usize,
    y: i32,
    keyboard:bool,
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
    read_at:unsafe extern "C" fn(u32,*const u8,u32,u32,*mut u8,u32)->i32,
    show_image:unsafe extern "C" fn(u32,*const u8,u32)->i32,
    confirm_delete:unsafe extern "C" fn(u32,*const u8,u32,u32)->i32,
    remove_file:unsafe extern "C" fn(u32,*const u8,u32)->i32,
    navigate:unsafe extern "C" fn(u32,u32)->i32,
    configure_page:unsafe extern "C" fn(u32,i32,u32)->i32,
    keyboard:unsafe extern "C" fn(u32,u32)->i32,
    chinese_keyboard:unsafe extern "C" fn(u32,*const CandidateBar)->i32,
    input_preview:unsafe extern "C" fn(u32,*const u8,*const u8)->i32,
    text_panel:unsafe extern "C" fn(u32,*const u8,u32,u32,i32)->i32,
    action_pair:unsafe extern "C" fn(u32,*const u8,u32,*const u8,u32)->i32,
    preference: unsafe extern "C" fn(u32,*const u8,*const u8,*const u8,*const u8,u32,u32)->i32,
}

#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(mem::size_of::<UiV1>() == 20);
    assert!(mem::offset_of!(FileUiV1,read_at)==28);
    assert!(mem::offset_of!(FileUiV1,configure_page)==48);
    assert!(mem::size_of::<FileUiV1>() == 76);
    assert!(mem::size_of::<DirectoryEntry>() == 98);
};

pub(crate) unsafe fn create(root: *mut c_void) {
    KEYBOARD_SCROLL=chaos_ui::KeyboardScroll::new();
    if !SURFACE.is_null() {platform::lvx_object_delete(SURFACE);}
    release_image();
    CONFIRMATION=None;DELETE_PERMIT=None;
    ROOT = root;
    SURFACE = ptr::null_mut();
    CLOCK = ptr::null_mut();
    SELECTED = ptr::replace(ptr::addr_of_mut!(OPENING), None);
    FROM_MANAGER = matches!(SELECTED, Some(_));
    DEPTH = 0;
    STACK[0] = 0;
    VISIBLE = false;
    DIRTY = true;
}

pub(crate) unsafe fn resume() {
    if let Some(index) = ptr::replace(ptr::addr_of_mut!(OPENING), None) {
        SELECTED = Some(index);
        FROM_MANAGER = true;
        DEPTH = 0;
        STACK[0] = 0;
        DIRTY = true;
    }
    VISIBLE = true;
    repaint();
}

pub(crate) unsafe fn pause() {
    if matches!(INPUT_RETURN,Some(_)) {crate::cube_input::cancel();input_routes();}
    VISIBLE = false;
    DELETE_PERMIT=None;
}

pub(crate) unsafe fn destroy() {
    crate::cube_input::abandon();INPUT_RETURN=None;
    KEYBOARD_SCROLL=chaos_ui::KeyboardScroll::new();
    // Firmware deletes the root after this callback. Remove our child first
    // so no native image widget can reference a freed descriptor or pixels.
    if !SURFACE.is_null() {platform::lvx_object_delete(SURFACE);}
    release_image();
    CONFIRMATION=None;DELETE_PERMIT=None;
    ROOT = ptr::null_mut();
    SURFACE = ptr::null_mut();
    CLOCK = ptr::null_mut();
    VISIBLE = false;
    SELECTED = None;
    FROM_MANAGER = false;
    DIRTY = true;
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
    input_routes();
    if !VISIBLE || !DIRTY || ROOT.is_null() {
        return;
    }
    DIRTY = false;
    KEYBOARD_EDIT_PENDING=false;
    KEYBOARD_SCROLL.capture(&components::keyboard_backend());
    CLOCK = ptr::null_mut();
    if !SURFACE.is_null() {
        platform::lvx_object_delete(SURFACE);
    }
    release_image();
    CONFIRMATION=None;
    NAVIGATE=None;
    let b = components::backend();
    SURFACE = chaos_ui::page_surface(&b, ROOT);
    if SURFACE.is_null() {
        return;
    }
    let page = SELECTED.and_then(active_pages);
    let number = STACK[DEPTH];
    let title = match page {
        Some((resident, _)) => text((resident.title)(number), 128).unwrap_or("功能\0".as_bytes()),
        None => "更多\0".as_bytes(),
    };
    // Keep the same fixed header and scrolling surface as the core pages.
    ui::add_image(SURFACE, BACK_ICON, 6, 6);
    let header = chaos_ui::titled_header(&b, &ui::overlay_backend(), SURFACE, title, back);
    CLOCK = header.clock;
    clock();
    let content = chaos_ui::page_content(&b, SURFACE);
    if content.is_null() {
        return;
    }
    platform::lv_obj_set_scroll_dir(content, platform::LV_DIR_VER);
    platform::lv_obj_set_scrollbar_mode(content, platform::LV_SCROLLBAR_MODE_OFF);

    if let Some((resident, owner)) = page {
        ACTIONS = [None; 96];
        RENDER = Some(Render {
            owner,
            content,
            title: header.title,
            directory: resident.directory,
            count: 0,
            y: 6,
            keyboard:false,
        });
        // Optional common layout tail follows the existing file-tools prefix;
        // earlier callbacks and all offsets retain their original contracts.
        let size = mem::size_of::<FileUiV1>();
        let api = FileUiV1 {
            ui: UiV1 {
                size: size as u32,
                abi: 1,
                owner,
                parent: content as u32,
                row,
            },
            read_directory,
            read_preview,
            read_at,show_image,confirm_delete,remove_file,navigate,configure_page,keyboard,chinese_keyboard,input_preview,text_panel,action_pair,preference,
        };
        let status = (resident.render)(number, ptr::addr_of!(api).cast());
        let frame = ptr::replace(ptr::addr_of_mut!(RENDER), None).unwrap();
        DELETE_PERMIT=None;
        if let Some(mode)=NAVIGATE {
            if mode==3 {
                SELECTED=None;
                if FROM_MANAGER {FROM_MANAGER=false;platform::activity_page_back();return;}
            } else if mode==2 {DEPTH=0;STACK[0]=0;} else if DEPTH>0 {DEPTH-=1;}
            DIRTY=true;
        }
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
            if crate::cube_input::managed_only(index) {continue;}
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
    DELETE_PERMIT=None;
    if matches!(INPUT_RETURN,Some(_)) {crate::cube_input::cancel();input_routes();return;}
    if matches!(SELECTED, None) {
        ui::back_clicked(event);
        return;
    }
    if DEPTH == 0 {
        SELECTED = None;
        DIRTY = true;
        if FROM_MANAGER {
            FROM_MANAGER = false;
            ui::back_clicked(event);
            return;
        }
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

/// Called by the Core manager on the native UI owner, outside module callbacks.
pub(crate) unsafe fn open_module(index: usize) {
    if cube_runtime::is_ui_owner() && active_pages(index).is_some() && crate::app::registered() {
        OPENING = Some(index);
        platform::activity_page_goto((u32::from(crate::app::app_id()) << 16)
            | u32::from(crate::core_pages::TOOLS_ID), 0, 0, 0);
    }
}

#[inline(never)]
unsafe fn dispatch_click(action_index: usize, event: *mut c_void) {
    if !clicked(event) {return;}
    // While waiting for the deferred repaint, the visible key objects and their
    // action table are still alive. Accept further scalar/backspace events from
    // that same keyboard, preserving input order. Candidate and layout actions
    // stay blocked until repaint, so stale candidates cannot choose a new word.
    let editing=action_index>=ROWS && action_index<96
        && matches!(INPUT_RETURN,Some(_))
        && ACTIONS[action_index].is_some_and(keyboard_edit_action);
    if DIRTY && !(editing && KEYBOARD_EDIT_PENDING) {return;}
    let Some(index) = SELECTED else {
        if active_pages(action_index).is_some() {
            SELECTED = Some(action_index);
            STACK[0] = 0;
            DEPTH = 0;
            DIRTY = true;
        }
        return;
    };
    if action_index >= 96 {
        return;
    }
    if let (Some((module, owner)), Some(action)) =
        (active_pages(index), ACTIONS[action_index])
    {
        EVENT = Some((owner, module.count));
        DELETE_PERMIT=match CONFIRMATION {
            Some(confirmation) if confirmation.owner==owner && confirmation.action==action && confirmation.button==action_index=>Some(confirmation),
            _=>None,
        };
        NEXT_PAGE = None;
        REDRAW = false;
        let result = (module.event)(STACK[DEPTH], u32::from(action));
        EVENT = None;
        KEYBOARD_EDIT_PENDING=editing && result==0 && REDRAW && matches!(NEXT_PAGE,None);
        if result == 0 {
            if let Some(page) = NEXT_PAGE {
                DEPTH += 1;
                STACK[DEPTH] = page;
                DIRTY = true;
            }
            DIRTY |= REDRAW;
        }
        input_routes();
    }
}

macro_rules! callbacks {
    ($($index:literal),+ $(,)?) => { [$(click::<$index>),+] };
}

const CLICK: [unsafe extern "C" fn(*mut c_void); 96] = callbacks!(
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
    26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49,
    50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63,
    64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95,
);

/// Privileged settings writes are accepted only from the selected module's
/// synchronous event callback, never from rendering or a retained table.
pub(crate) unsafe fn event_owner(owner: u32) -> bool {
    matches!(EVENT, Some((current, _)) if current == owner)
}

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
    let after = ((flags >> 12) & 15) as i32;
    let flags = flags & !0xf000;
    let gap = |default| if after == 0 { default } else { after };
    if frame.content as u32 != parent || frame.count >= ROWS || flags & !ROW_FLAGS != 0 {
        return 0;
    }
    if flags==ROW_INFO|ROW_GAP {
        if action>64 {return 0;}
        let space=chaos_ui::list_spacer(&components::backend(),frame.content,frame.y,action as i32);
        frame.y+=action as i32;
        return space as u32;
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
    let surface = if flags & ROW_HEADING != 0 {
        let heading=chaos_ui::section_heading(&b,frame.content,frame.y,title);
        frame.y+=50;
        heading
    } else if flags & ROW_PANEL != 0 {
        let (panel,height)=chaos_ui::viewer_text(&b,frame.content,frame.y,title);
        frame.y+=height+10;
        panel
    } else if flags & ROW_TEXT != 0 {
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
        frame.y += chaos_ui::radio_card_height(title)+gap(10);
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
        frame.y += 106 + gap(8);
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
        frame.y += height + gap(8);
        card.surface
    } else {
        let surface = chaos_ui::action_card(&b, frame.content, frame.y, title, button);
        frame.y += 106 + gap(8);
        surface
    };
    ACTIONS[frame.count] = button.map(|_| action as u16);
    frame.count += 1;
    surface as u32
}

/// Layout belongs to the page composition. Accept it at the beginning
/// of this owner's render, before any row exists; never retain an API borrow.
unsafe extern "C" fn configure_page(owner: u32, title_x: i32, top_gap: u32) -> i32 {
    if !cube_runtime::is_ui_owner() { return -13; }
    let Some(frame) = (&mut *ptr::addr_of_mut!(RENDER)).as_mut() else { return -22; };
    if frame.owner != owner || frame.count != 0 || !(-24..=24).contains(&title_x) || top_gap > 64 {
        return -22;
    }
    chaos_ui::header_title_offset(&components::backend(), frame.title, title_x);
    frame.y = 6 + top_gap as i32;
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

unsafe fn release_image() {
    drop(ptr::replace(ptr::addr_of_mut!(IMAGE),None));
}

unsafe fn file_path<'a>(owner:u32,path:*const u8,length:u32)->Result<&'a [u8],i32> {
    if !file_access(owner) || path.is_null() || !(1..=DATA_RELATIVE_PATH_BYTES as u32).contains(&length) {return Err(-22);}
    let bytes=slice::from_raw_parts(path,length as usize);
    if !chaos_sdk::valid_data_relative_path(bytes) {return Err(-22);}
    Ok(bytes)
}

unsafe extern "C" fn read_at(owner:u32,path:*const u8,length:u32,offset:u32,output:*mut u8,count:u32)->i32 {
    let Ok(path)=file_path(owner,path,length) else {return -22;};
    if output.is_null() || !(1..=PREVIEW_BYTES).contains(&count) {return -22;}
    let bytes=slice::from_raw_parts_mut(output,count as usize);
    bytes.fill(0);
    match platform::directory::read_cube_at(path,offset,bytes) {Ok(length)=>length as i32,Err(error)=>error}
}

unsafe extern "C" fn show_image(owner:u32,path:*const u8,length:u32)->i32 {
    let Ok(path)=file_path(owner,path,length) else {return -22;};
    if matches!(IMAGE,Some(_)) {return -16;}
    let image=match platform::file_image::Image::read(path) {Ok(image)=>image,Err(error)=>return error};
    let frame=(&mut *ptr::addr_of_mut!(RENDER)).as_mut().unwrap();
    let panel=chaos_ui::viewer_image(&components::backend(),&components::image_backend(),frame.content,
        frame.y,image.descriptor,image.width as i32,image.height as i32);
    if panel.is_null() {return -12;}
    frame.y+=490;
    IMAGE=Some(image);
    0
}

unsafe extern "C" fn confirm_delete(owner:u32,path:*const u8,length:u32,action:u32)->i32 {
    let Ok(path)=file_path(owner,path,length) else {return -22;};
    let frame=(&mut *ptr::addr_of_mut!(RENDER)).as_mut().unwrap();
    if action>u16::MAX as u32 || frame.count>=ROWS || matches!(CONFIRMATION,Some(_)) {return -22;}
    let mut value=Confirmation {owner,path:[0;DATA_RELATIVE_PATH_BYTES],length:path.len(),action:action as u16,button:frame.count};
    value.path[..path.len()].copy_from_slice(path);
    CONFIRMATION=Some(value);
    chaos_ui::delete_confirmation(&components::backend(),&components::image_backend(),SURFACE,
        concat!(env!("CHAOS_ASSET_DIR"),"/delete_confirm.bin\0").as_ptr().cast(),
        concat!(env!("CHAOS_ASSET_DIR"),"/delete_symbol.bin\0").as_ptr().cast(),Some(CLICK[frame.count]));
    ACTIONS[frame.count]=Some(action as u16);frame.count+=1;
    // Filename/path is live content below the Figma prompt, making the exact
    // target reviewable even when multiple files have similar names.
    let mut absolute=[0;DATA_RELATIVE_PATH_BYTES+7];
    absolute[..6].copy_from_slice(b"/data/");absolute[6..6+path.len()].copy_from_slice(path);
    if let Some(text)=chaos_ui::wrap_text(&absolute,12) {
        chaos_ui::label(&components::backend(),SURFACE,chaos_ui::LabelSpec {text:text.as_bytes(),size:24,x:20,y:354,..Default::default()});
        frame.y=274+i32::from(text.lines)*32+20;
    }
    0
}

unsafe extern "C" fn remove_file(owner:u32,path:*const u8,length:u32)->i32 {
    let Ok(path)=file_path(owner,path,length) else {return -22;};
    let Some(permit)=ptr::replace(ptr::addr_of_mut!(DELETE_PERMIT),None) else {return -13;};
    if permit.owner!=owner || &permit.path[..permit.length]!=path {return -13;}
    match platform::directory::remove_cube_file(path) {Ok(())=>0,Err(error)=>error}
}

unsafe extern "C" fn navigate(owner:u32,mode:u32)->i32 {
    if !cube_runtime::is_ui_owner() || !(&*ptr::addr_of!(RENDER)).as_ref().is_some_and(|r|r.owner==owner) || !matches!(mode,1|2|3) || matches!(NAVIGATE,Some(_)) {return -22;}
    DELETE_PERMIT=None;
    NAVIGATE=Some(mode);
    0
}

/// Current callback scope, used by copied public input buffers.
pub(crate) unsafe fn callback_owner(owner:u32)->bool {
    event_owner(owner) || (&*ptr::addr_of!(RENDER)).as_ref().is_some_and(|r|r.owner==owner)
}
unsafe fn input_routes() {
    if crate::cube_input::take_return() {
        if let Some(saved)=ptr::replace(ptr::addr_of_mut!(INPUT_RETURN),None) {
            SELECTED=saved.selected.filter(|i|active_pages(*i).is_some());
            STACK=saved.stack;DEPTH=saved.depth;DIRTY=true;
            if let Some((caller,action))=crate::cube_input::take_completion() {
                if let Some((module,owner))=SELECTED.and_then(active_pages).filter(|(_,owner)|*owner==caller) {
                    EVENT=Some((owner,module.count));
                    NEXT_PAGE=None;REDRAW=false;
                    let result=(module.event)(STACK[DEPTH],action);
                    EVENT=None;
                    if result==0 {
                        if let Some(page)=NEXT_PAGE {STACK[DEPTH]=page;}
                    }
                }
            }
        }
    }
    if let Some((index,page))=crate::cube_input::take_route() {
        if matches!(INPUT_RETURN,None) && active_pages(index).is_some() {
            KEYBOARD_SCROLL=chaos_ui::KeyboardScroll::new();
            INPUT_RETURN=Some(InputReturn {selected:SELECTED,stack:STACK,depth:DEPTH});
            SELECTED=Some(index);DEPTH=0;STACK[0]=page;DIRTY=true;
        } else {crate::cube_input::abandon();}
    }
}
unsafe extern "C" fn keyboard(owner:u32,mode:u32)->i32 {draw_keyboard(owner,mode,&[])}
#[repr(C)]
struct CandidateBar {size:u32,count:u32,words:[[u8;49];12]}
unsafe extern "C" fn chinese_keyboard(owner:u32,candidates:*const CandidateBar)->i32 {
    if !cube_runtime::is_ui_owner() {return -13;}
    if candidates.is_null() || !candidates.is_aligned() {return -22;}
    let bar=&*candidates;
    if bar.size!=mem::size_of::<CandidateBar>() as u32 || bar.count>12 {return -22;}
    let mut values:[&[u8];12]=[b"\0";12];
    for (index,word) in bar.words.iter().take(bar.count as usize).enumerate() {
        let Some(end)=word.iter().position(|byte|*byte==0) else{return -22;};
        if end==0 || str::from_utf8(&word[..end]).is_err() || word[..end].iter().any(u8::is_ascii_control) {return -22;}
        values[index]=&word[..=end];
    }
    draw_keyboard(owner,3,&values[..bar.count as usize])
}
unsafe fn draw_keyboard(owner:u32,mode:u32,candidates:&[&[u8]])->i32 {
    if !cube_runtime::is_ui_owner() {return -13;}
    let Some(index)=SELECTED else{return -22;};
    if !crate::cube_input::managed_only(index) || matches!(INPUT_RETURN,None) || mode>4 {return -22;}
    if mode==4 && crate::cube_input::kind(owner)!=1 {return -22;}
    let Some(frame)=(&mut *ptr::addr_of_mut!(RENDER)).as_mut() else{return -22;};
    if frame.owner!=owner || frame.keyboard {return -22;}
    frame.keyboard=true;
    let b=components::backend();
    // Fixed 196px input panel below 204px scrollable content and 80px header.
    let height=if mode==4 {chaos_ui::NUMERIC_KEYBOARD_HEIGHT}else{196};
    (b.object_set_size)(frame.content,336,400-height);
    macro_rules! icon {($name:literal)=>{concat!(env!("CHAOS_ASSET_DIR"),"/keyboard_",$name,".bin\0").as_ptr().cast()};}
    let icons=chaos_ui::KeyboardIcons {hide:icon!("hide"),shift:icon!("shift"),caps:icon!("caps"),
        backspace:icon!("backspace"),space:icon!("space"),english:icon!("english")};
    let mut slot=ROWS;
    if mode==4 {
        let root=chaos_ui::numeric_keyboard_panel(&b,&components::image_backend(),SURFACE,480-height,
            icons.backspace,|key| {if slot>=96 {return None;} ACTIONS[slot]=Some(key);
                let cb=CLICK[slot];slot+=1;Some(cb)});
        return if root.is_null() {-12}else{0};
    }
    let root=chaos_ui::keyboard_panel_stateful(&b,&components::image_backend(),&components::keyboard_backend(),
        SURFACE,284,match mode {0=>chaos_ui::KeyLayout::Lower,1=>chaos_ui::KeyLayout::Upper,2=>chaos_ui::KeyLayout::Symbols,_=>chaos_ui::KeyLayout::Chinese},icons,
        candidates,&mut *ptr::addr_of_mut!(KEYBOARD_SCROLL),
        |key| {if slot>=96 {return None;} ACTIONS[slot]=Some(key);let cb=CLICK[slot];slot+=1;Some(cb)});
    if root.is_null() {-12}else{0}
}

fn keyboard_edit_action(action:u16)->bool {
    (32..=126).contains(&action) || action==chaos_ui::KEYBOARD_BACKSPACE
        || action==chaos_ui::KEYBOARD_ENTER || action>267 // Unicode symbols; 256..267 are candidate selections.
}
unsafe extern "C" fn input_preview(owner:u32,committed:*const u8,composing:*const u8)->i32 {
    if !cube_runtime::is_ui_owner() {return -13;}
    let Some(frame)=(&mut *ptr::addr_of_mut!(RENDER)).as_mut() else{return -22;};
    if frame.owner!=owner || frame.count>=ROWS || frame.keyboard {return -22;}
    let Some(committed)=text(committed,512) else{return -22;};
    let composing=if composing.is_null() {None}else {
        let Some(value)=text(composing,32) else{return -22;};Some(value)
    };
    let (preview,height)=chaos_ui::input_preview(&components::backend(),frame.content,frame.y,committed,composing);
    if preview.is_null() {return -22;}
    frame.y+=height+10;frame.count+=1;0
}

unsafe extern "C" fn text_panel(owner:u32,bytes:*const u8,length:u32,height:u32,top_offset:i32)->i32 {
    if !cube_runtime::is_ui_owner() {return -13;}
    let Some(frame)=(&mut *ptr::addr_of_mut!(RENDER)).as_mut().filter(|r|r.owner==owner) else{return -13;};
    if bytes.is_null() || length>1024 || !(60..=480).contains(&height) || !(-6..=64).contains(&top_offset) {return -22;}
    let input=slice::from_raw_parts(bytes,length as usize);
    let Ok(text)=str::from_utf8(input) else{return -22;};
    if text.chars().any(|c|c=='\0' || c.is_control() && c!='\n' && c!='\t') {return -22;}
    let mut copied=[0;1025];copied[..input.len()].copy_from_slice(input);
    let y=frame.y+top_offset;
    let panel=chaos_ui::fixed_text_panel(&components::backend(),frame.content,y,height as i32,&copied);
    if panel.is_null() {return -12;}frame.y=y+height as i32+8;0
}
unsafe extern "C" fn action_pair(owner:u32,left:*const u8,left_action:u32,right:*const u8,right_action:u32)->i32 {
    if !cube_runtime::is_ui_owner() {return -13;}
    let Some(frame)=(&mut *ptr::addr_of_mut!(RENDER)).as_mut().filter(|r|r.owner==owner) else{return -13;};
    if frame.count+2>ACTIONS.len() || left_action>65535 || right_action>65535 {return -22;}
    let (Some(left),Some(right))=(text(left,64),text(right,64)) else{return -22;};
    let first=frame.count;
    let buttons=chaos_ui::action_pair(&components::backend(),frame.content,frame.y,left,right,
        (left_action!=0).then_some(CLICK[first]),(right_action!=0).then_some(CLICK[first+1]));
    if buttons.iter().any(|b|b.obj.is_null()) {return -12;}
    ACTIONS[first]=(left_action!=0).then_some(left_action as u16);ACTIONS[first+1]=(right_action!=0).then_some(right_action as u16);
    frame.count+=2;frame.y+=81;0
}

unsafe extern "C" fn preference(
    owner: u32, title: *const u8, detail: *const u8, first: *const u8,
    second: *const u8, action: u32, selected: u32,
) -> i32 {
    if !cube_runtime::is_ui_owner() { return -13; }
    let Some(frame) = (&mut *ptr::addr_of_mut!(RENDER)).as_mut().filter(|r| r.owner == owner)
        else { return -13; };
    let (Some(title), Some(detail), Some(first)) = (text(title, 63), text(detail, 192), text(first, 32))
        else { return -22; };
    let second = if second.is_null() { None } else {
        let Some(value) = text(second, 32) else { return -22; };
        Some(value)
    };
    let index = frame.count;
    let count = 1 + usize::from(second.is_some());
    if selected > 1 || action == 0 || action > 65536 - count as u32 || index + count > ROWS {
        return -22;
    }
    let spec = chaos_ui::Preference {
        title, detail, first, second, selected: selected != 0,
        click: [CLICK[index], CLICK[index + count - 1]],
    };
    let Some((_, height)) = chaos_ui::preference_card(&components::backend(), frame.content, frame.y, spec)
        else { return -12; };
    for offset in 0..count { ACTIONS[index + offset] = Some((action + offset as u32) as u16); }
    frame.count += count;
    frame.y += height + if height == 229 { 6 } else { 7 };
    0
}
