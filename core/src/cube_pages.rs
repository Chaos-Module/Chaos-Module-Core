//! Present approved Cube modules inside the native Chaos Tools activity.

use crate::{components, cube_intake::COUNT, cube_runtime, platform, ui};
use chaos_sdk::{DirectoryEntry, DATA_RELATIVE_PATH_BYTES};
use core::{ffi::c_void, mem, ptr, slice, str};

#[cfg(chaos_target_generated)]
mod editor;
#[cfg(chaos_target_generated)]
pub(crate) unsafe fn dragging_card() -> bool { editor::dragging() }
#[cfg(chaos_target_generated)]
mod keyboard_motion;
#[cfg(chaos_target_generated)]
mod transition;

#[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
mod app_confirm;
mod cards;
#[cfg(chaos_application_service)]
pub(crate) mod satellite;
#[cfg(chaos_application_service)]
pub(crate) unsafe fn changing_or_rendering_gnss(owner:u32)->bool {
    (&*ptr::addr_of!(RENDER)).as_ref().is_some_and(|r|r.owner==owner && r.count==0)
}
#[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
pub(crate) mod provider_route;
#[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
mod status_rows;
#[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
pub(crate) use app_confirm::{app_permit, app_prompt};
#[cfg(chaos_target_generated)]
pub(crate) mod extension;
const PAGE_DEPTH: usize = 8;
const LIST_BOOKMARKS: usize = 16;
#[cfg(chaos_target_generated)]
pub(crate) mod scrolling;
pub(crate) const ROWS: usize = 32;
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
const ROW_PRIMARY:u32=2048;
const ROW_MENU:u32=1 << 16;
const ROW_FLAGS: u32 =
    ROW_MENU | ROW_PRIMARY |
    ROW_INFO | ROW_LINK | ROW_SWITCH | ROW_CHECKED | ROW_RADIO | ROW_TEXT | ROW_WRAP | ROW_MARQUEE | ROW_HEADING | ROW_PANEL | ROW_GAP;

// These values belong to the firmware's UI owner. Host callbacks check the
// calling task before accessing them and are accepted only during an event.
static mut ROOT: *mut c_void = ptr::null_mut();
static mut SURFACE: *mut c_void = ptr::null_mut();
#[cfg(chaos_target_generated)]
static mut PAGE_LAYER: Option<transition::Body> = None;
static CLOCK_PAINT: ui::ClockPaint = ui::ClockPaint::new();
static mut CLOCK: *mut c_void = ptr::null_mut();
static mut VISIBLE: bool = false;
static mut DIRTY: bool = false;
// Passive owner updates must never retire a layer midway through a push.
// Explicit taps, route changes and module removal still set DIRTY immediately.
#[cfg(chaos_target_generated)]
static mut REFRESH_PENDING: bool = false;

#[cfg(chaos_target_generated)]
pub(crate) unsafe fn transitioning() -> bool {
    transition::active() || crate::navigation::transitioning()
}
static mut ENTRY_PAGE:Option<(usize,u32)>=None;
unsafe fn entry_page()->u32{
    ptr::replace(ptr::addr_of_mut!(ENTRY_PAGE),None).filter(|&(i,_)|Some(i)==SELECTED).map_or(0,|(_,p)|p)
}
#[cfg(any(chaos_surface_services, chaos_p65, chaos_n67))]
pub(crate) unsafe fn open_app_icon(index:usize,page:u32) {
    if active_pages(index).is_some_and(|(pages,_)|pages.count>page) {
        ENTRY_PAGE=Some((index,page));
        open_module(index);
    }
}
static mut SELECTED: Option<usize> = None;
static mut FROM_MANAGER: bool = false;
static mut OPENING: Option<usize> = None;
static mut STACK: [u32; PAGE_DEPTH] = [0; PAGE_DEPTH];
#[cfg(any(chaos_surface_services, chaos_p65))]
pub(crate) unsafe fn pointer_page() -> [u32; 4] {
    if !VISIBLE { return [0; 4]; }
    let mode = 1 | ((editor::active() as u32) << 1)
        | (matches!(INPUT_RETURN, Some(_)) as u32) << 2
        | ((DIALOG_OPTIONS as u32) << 3);
    [SELECTED.map_or(0, |i| i + 1) as u32, DEPTH as u32, STACK[DEPTH], mode]
}
static mut DEPTH: usize = 0;
static mut EVENT: Option<(u32, u32)> = None;
static mut NEXT_PAGE: Option<u32> = None;
static mut REDRAW: bool = false;
static mut RENDER: Option<Render> = None;
static mut ACTIONS: [Option<u16>; 96] = [None; 96];
#[cfg(chaos_target_generated)]
static mut CHOICES: [Option<Choice>; ROWS] = [None; ROWS];

#[cfg(chaos_target_generated)]
#[derive(Clone, Copy)]
struct Choice {
    action: u16,
    kind: u32,
    checked: bool,
    track: *mut c_void,
    position: i32,
}

#[derive(Clone,Copy)]
struct InputReturn {selected:Option<usize>,stack:[u32;PAGE_DEPTH],depth:usize}
static mut INPUT_RETURN:Option<InputReturn>=None;
static mut DIALOG_COLLAPSED: bool = false;
static mut CANDIDATES_OPEN: bool = false;
static mut DIALOG_OPTIONS: bool = false;
static mut KEYBOARD_EDIT_PENDING:bool=false;
// Only the current input surface can submit. The motion registry is bounded
// and can omit new controls while the retiring page still owns its slots.
static mut INPUT_SUBMIT: *mut c_void = ptr::null_mut();
static mut REPAINT_TIMER: *mut c_void = ptr::null_mut();
static mut KEYBOARD_SCROLL:chaos_ui::KeyboardScroll=chaos_ui::KeyboardScroll::new();
static mut IMAGE:Option<platform::file_image::Image>=None;
static mut CONFIRMATION:Option<Confirmation>=None;
static mut DELETE_PERMIT:Option<Confirmation>=None;
static mut NAVIGATE:Option<u32>=None;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Route {
    owner: Option<u32>,
    depth: usize,
    page: u32,
    input: bool,
}

impl Route {
    fn reading_slot(self) -> usize {
        if self.owner.is_none() { PAGE_DEPTH + usize::from(self.page == 1) } else { self.depth }
    }
}

struct Presented {
    route: Route,
    content: *mut c_void,
    list: Option<ListIdentity>,
    list_navigation: Option<ListNavigation>,
    #[cfg(chaos_target_generated)]
    body: Option<transition::Body>,
    #[cfg(chaos_target_generated)]
    window: Option<scrolling::Window>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ListIdentity { low: u32, high: u32, offset: u32 }

#[derive(Clone, Copy)]
struct ListNavigation { depth: u32, back_action: Option<u16> }

impl ListIdentity {
    fn same_collection(self, other: Self) -> bool {
        self.low == other.low && self.high == other.high
    }
}

#[derive(Clone, Copy)]
struct ListBookmark { route: Route, list: ListIdentity, y: i32 }

static mut PRESENTED: Option<Presented> = None;
static mut READING: [Option<(Route, i32)>; PAGE_DEPTH + 2] = [None; PAGE_DEPTH + 2];
static mut BOOKMARKS: [Option<ListBookmark>; LIST_BOOKMARKS] = [None; LIST_BOOKMARKS];

#[cfg(chaos_target_generated)]
unsafe fn bookmark_y(route: Route, list: ListIdentity) -> Option<i32> {
    (&*ptr::addr_of!(BOOKMARKS)).iter().flatten().find(|bookmark|
        bookmark.route == route && bookmark.list == list).map(|bookmark| bookmark.y)
}

#[cfg(chaos_target_generated)]
unsafe fn remember_list(route: Route, list: ListIdentity, y: i32) {
    let bookmarks = &mut *ptr::addr_of_mut!(BOOKMARKS);
    let end = bookmarks
        .iter()
        .position(|entry| {
            entry.is_some_and(|bookmark| bookmark.route == route && bookmark.list == list)
        })
        .unwrap_or(LIST_BOOKMARKS - 1);
    bookmarks[..=end].rotate_right(1);
    bookmarks[0] = Some(ListBookmark { route, list, y });
}

#[derive(Clone,Copy)]
struct Confirmation {owner:u32,path:[u8;DATA_RELATIVE_PATH_BYTES],length:usize,action:u16,button:usize}

struct Render {
    owner: u32,
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    changing_page: bool,
    content: *mut c_void,
    title: *mut c_void,
    directory: bool,
    count: usize,
    content_top: i32,
    y: i32,
    keyboard:bool,
    composer: *mut c_void,
    list: Option<ListIdentity>,
    list_navigation: Option<ListNavigation>,
    #[cfg(chaos_target_generated)]
    previous_choices: [Option<Choice>; ROWS],
    #[cfg(chaos_target_generated)]
    window: Option<scrolling::Window>,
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
    identify_list: unsafe extern "C" fn(u32, u32, u32, u32) -> i32,
    list_navigation: unsafe extern "C" fn(u32, u32, u32) -> i32,
    candidate_page: unsafe extern "C" fn(u32, *const CandidateBar, u32) -> i32,
    preference: unsafe extern "C" fn(u32,*const u8,*const u8,*const u8,*const u8,u32,u32)->i32,
    list_window: unsafe extern "C" fn(u32,u32,u32)->i32,
    status_card: unsafe extern "C" fn(u32,*const cards::Status)->i32,
    styled_pair: unsafe extern "C" fn(u32,*const u8,u32,*const u8,u32,u32)->i32,
    edition: unsafe extern "C" fn(u32,*const u8,*const u8)->i32,
    masked_keypad: unsafe extern "C" fn(u32,u32,u32)->i32,
    status_window: unsafe extern "C" fn(u32,u32,u32)->i32,
}

#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(mem::size_of::<UiV1>() == 20);
    assert!(mem::offset_of!(FileUiV1,read_at)==28);
    assert!(mem::offset_of!(FileUiV1,configure_page)==48);
    assert!(mem::offset_of!(FileUiV1, text_panel) == 64);
    assert!(mem::offset_of!(FileUiV1, action_pair) == 68);
    assert!(mem::offset_of!(FileUiV1, identify_list) == 72);
    assert!(mem::offset_of!(FileUiV1, list_navigation) == 76);
    assert!(mem::offset_of!(FileUiV1, candidate_page) == 80);
    assert!(mem::offset_of!(FileUiV1, preference) == 84);
    assert!(mem::offset_of!(FileUiV1, list_window) == 88);
    assert!(mem::offset_of!(FileUiV1, status_card) == 92);
    assert!(mem::offset_of!(FileUiV1, masked_keypad) == 104);
    assert!(mem::offset_of!(FileUiV1, status_window) == 108);
    assert!(mem::size_of::<FileUiV1>() == 112);
    assert!(mem::size_of::<DirectoryEntry>() == 98);
};

fn file_ui(owner: u32, content: *mut c_void) -> FileUiV1 {
    let size = mem::size_of::<FileUiV1>();
    FileUiV1 {
        ui: UiV1 {
            size: size as u32,
            abi: 1,
            owner,
            parent: content as u32,
            row,
        },
        read_directory,
        read_preview,
        read_at,show_image,confirm_delete,remove_file,navigate,configure_page,keyboard,chinese_keyboard,input_preview,text_panel,action_pair,
        identify_list, list_navigation: configure_list_navigation, candidate_page, preference, list_window,
        status_card: cards::status_card, styled_pair: cards::styled_pair, edition: cards::edition,
        masked_keypad: cards::masked_keypad, status_window,
    }
}

unsafe extern "C" fn status_window(owner: u32, before: u32, after: u32) -> i32 {
    #[cfg(chaos_target_generated)]
    { scrolling::register(owner, before, after, true) }
    #[cfg(not(chaos_target_generated))]
    { let _ = (owner, before, after); -38 }
}

unsafe extern "C" fn list_window(owner: u32, before: u32, after: u32) -> i32 {
    #[cfg(chaos_target_generated)]
    { scrolling::register(owner, before, after, false) }
    #[cfg(not(chaos_target_generated))]
    { let _ = (owner, before, after); -38 }
}

pub(crate) unsafe fn create(root: *mut c_void) {
    #[cfg(chaos_application_service)]
    if satellite::detach() { DIRTY = true; }
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    { status_rows::clear(); status_rows::forget_mounted(); }
    #[cfg(any(chaos_scoped_files, chaos_n67_scoped_files))]
    deferred::invalidate();
    cards::cancel_masked();
    #[cfg(chaos_target_generated)]
    editor::reset();
    cancel_repaint();
    #[cfg(chaos_target_generated)]
    { keyboard_motion::reset(); transition::finish(); }
    KEYBOARD_SCROLL=chaos_ui::KeyboardScroll::new();
    #[cfg(chaos_target_generated)]
    transition::Retired::take().discard();
    #[cfg(not(chaos_target_generated))]
    {
        if !SURFACE.is_null() {platform::lvx_object_delete(SURFACE);}
        release_image();
    }
    CONFIRMATION=None;DELETE_PERMIT=None;
    ROOT = root;
    PRESENTED = None;
    #[cfg(chaos_target_generated)]
    { CHOICES = [None; ROWS]; }
    READING = [None; PAGE_DEPTH + 2];
    BOOKMARKS = [None; LIST_BOOKMARKS];
    INPUT_SUBMIT = ptr::null_mut();
    SURFACE = ptr::null_mut();
    CLOCK = ptr::null_mut();
    SELECTED = ptr::replace(ptr::addr_of_mut!(OPENING), None);
    FROM_MANAGER = matches!(SELECTED, Some(_));
    DEPTH = 0;
    STACK[0] = entry_page();
    VISIBLE = false;
    DIRTY = true;
}

pub(crate) unsafe fn resume() {
    if let Some(index) = ptr::replace(ptr::addr_of_mut!(OPENING), None) {
        cards::cancel_masked();
        #[cfg(chaos_target_generated)]
        editor::reset();
        READING[0] = None;
        SELECTED = Some(index);
        FROM_MANAGER = true;
        DEPTH = 0;
        STACK[0] = entry_page();
        DIRTY = true;
    }
    VISIBLE = true;
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    if provider_route::recreated() {
        return;
    }
    repaint();
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    status_rows::resume();
}

pub(crate) unsafe fn pause() {
    #[cfg(chaos_application_service)]
    if satellite::detach() { DIRTY = true; }
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    status_rows::pause();
    #[cfg(any(chaos_scoped_files, chaos_n67_scoped_files))]
    deferred::invalidate();
    #[cfg(any(chaos_scoped_files, chaos_n67_scoped_files))]
    if SELECTED.is_some_and(|i| crate::cube_intake::service_role(i) == 8) { DIRTY = true; }
    cards::cancel_masked();
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    {
        DIRTY |= platform::p67_apps::access::suspend();
    }
    #[cfg(chaos_target_generated)]
    editor::cancel();
    cancel_repaint();
    #[cfg(chaos_target_generated)]
    { keyboard_motion::reset(); transition::finish(); }
    if matches!(INPUT_RETURN,Some(_)) {crate::cube_input::cancel();input_routes();}
    VISIBLE = false;
    DELETE_PERMIT=None;
}

/// Transfer only inert native controls to the launcher's bounded cleanup
/// queue. Images and transient input always use synchronous destruction.
#[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
pub(crate) unsafe fn retire_hidden_list(layer: crate::page_transition::PageLayer) -> bool {
    if VISIBLE || ROOT != layer.canvas || matches!(IMAGE, Some(_)) || matches!(PAGE_LAYER, None)
        || matches!(CONFIRMATION, Some(_)) || matches!(INPUT_RETURN, Some(_))
    { return false; }
    let Some(view) = (&*ptr::addr_of!(PRESENTED)).as_ref() else { return false; };
    if view.route.input || view.window.is_some() || !status_rows::retire(view.content, layer) {
        return false;
    }
    // The outer clip now owns all descendants, including this inner layer.
    PAGE_LAYER = None;
    INPUT_SUBMIT = ptr::null_mut();
    SURFACE = ptr::null_mut();
    true
}

pub(crate) unsafe fn destroy() {
    #[cfg(chaos_application_service)]
    if satellite::detach() { DIRTY = true; }
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    {
        status_rows::clear();
        status_rows::forget_mounted();
    }
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    provider_route::destroy();
    cards::cancel_masked();
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    platform::p67_apps::access::suspend();
    #[cfg(chaos_target_generated)]
    editor::reset();
    cancel_repaint();
    #[cfg(chaos_target_generated)]
    { keyboard_motion::reset(); transition::finish(); }
    crate::cube_input::abandon();INPUT_RETURN=None;
    KEYBOARD_SCROLL=chaos_ui::KeyboardScroll::new();
    // Firmware deletes the root after this callback. Remove our child first
    // so no native image widget can reference a freed descriptor or pixels.
    #[cfg(chaos_target_generated)]
    transition::Retired::take().discard();
    #[cfg(not(chaos_target_generated))]
    {
        if !SURFACE.is_null() {platform::lvx_object_delete(SURFACE);}
        release_image();
    }
    CONFIRMATION=None;DELETE_PERMIT=None;
    ROOT = ptr::null_mut();
    #[cfg(chaos_target_generated)]
    { REFRESH_PENDING = false; }
    PRESENTED = None;
    READING = [None; PAGE_DEPTH + 2];
    BOOKMARKS = [None; LIST_BOOKMARKS];
    INPUT_SUBMIT = ptr::null_mut();
    SURFACE = ptr::null_mut();
    CLOCK = ptr::null_mut();
    VISIBLE = false;
    SELECTED = None;
    FROM_MANAGER = false;
    DIRTY = true;
}

// The UI-owner timer can run between an input event and its one-shot
// redraw. Avoid revalidating the outgoing page in that gap.
#[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
pub(crate) unsafe fn pending_redraw() -> bool {
    VISIBLE && DIRTY
}

#[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
pub(crate) unsafe fn on_tools_list() -> bool {
    VISIBLE
        && !DIRTY
        && matches!(SELECTED, None)
        && !editor::active()
        && (&*ptr::addr_of!(PRESENTED))
            .as_ref()
            .is_some_and(|p| p.route.owner.is_none() && !p.route.input && p.route.page == 0)
}

#[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
pub(crate) unsafe fn changing_page(owner: u32) -> bool {
    (&*ptr::addr_of!(RENDER)).as_ref().is_some_and(|r| r.owner == owner && r.changing_page)
}

#[cfg(any(chaos_application_service, chaos_scoped_files, chaos_n67_scoped_files))]
pub(crate) unsafe fn visible_owner(owner:u32) -> bool {
    VISIBLE && SELECTED.and_then(active_pages).is_some_and(|(_,id)|id==owner)
}
#[cfg(chaos_target_generated)]
pub(crate) unsafe fn refresh_owner(owner: u32) {
    if VISIBLE && SELECTED.and_then(active_pages).is_some_and(|(_, id)| id == owner) {
        if transitioning() {
            REFRESH_PENDING = true;
        } else {
            DIRTY = true;
        }
    }
}

pub(crate) unsafe fn mark_changed(index: usize) {
    crate::homepage::changed();
    if SELECTED == Some(index) && cube_runtime::active(index).is_none() {
        #[cfg(chaos_target_generated)]
        if extension::selected() {
            DEPTH = 0;
            STACK[0] = 0;
            DIRTY = true;
            return;
        }
        SELECTED = None;
    }
    DIRTY = true;
}

pub(crate) unsafe fn clock() {
    #[cfg(chaos_target_generated)]
    extension::refresh();
    CLOCK_PAINT.refresh(CLOCK);
}

pub(crate) unsafe fn repaint() {
    input_routes();
    if !VISIBLE || ROOT.is_null() { return; }
    #[cfg(chaos_target_generated)]
    if REFRESH_PENDING {
        if !DIRTY && transitioning() { return; }
        REFRESH_PENDING = false;
        DIRTY = true;
    }
    if !DIRTY { return; }
    cancel_repaint();
    #[cfg(chaos_target_generated)]
    if keyboard_motion::closing() { return; }
    #[cfg(chaos_target_generated)]
    editor::unmount();
    #[cfg(chaos_application_service)]
    satellite::detach();
    let page = SELECTED.and_then(active_pages);
    #[cfg(chaos_target_generated)]
    let editing_cards = editor::active();
    #[cfg(not(chaos_target_generated))]
    let editing_cards = false;
    let route = Route {
        owner: page.map(|(_, owner)| owner),
        depth: if page.is_some() { DEPTH } else { 0 },
        page: if page.is_some() { STACK[DEPTH] } else { u32::from(editing_cards) },
        input: matches!(INPUT_RETURN, Some(_)),
    };
    // File UI methods exist only during render. Carry a confirmed path to
    // exactly the next repaint of the same dialog, never across navigation.
    // A theme key starts with NUL and can only be consumed during its event.
    let file_permit = ptr::replace(ptr::addr_of_mut!(DELETE_PERMIT), None).filter(|p| {
        p.path[0] != 0 && route.owner == Some(p.owner) && !route.input
            && (&*ptr::addr_of!(PRESENTED)).as_ref().is_some_and(|v| v.route == route)
    });
    #[cfg(chaos_target_generated)]
    let departure = keyboard_motion::take_departure(route.input);
    DIRTY = false;
    #[cfg(chaos_target_generated)]
    let was_confirmation = matches!(CONFIRMATION, Some(_));
    #[cfg(chaos_target_generated)]
    let interrupted = transition::finish();
    #[cfg(chaos_target_generated)]
    let previous = ptr::replace(ptr::addr_of_mut!(PRESENTED), None);
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    let changing_page = status_rows::navigating(route, previous.as_ref(), FROM_MANAGER, was_confirmation);
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    status_rows::begin(route, changing_page);
    #[cfg(chaos_target_generated)]
    let previous_choices = {
        let old = ptr::replace(ptr::addr_of_mut!(CHOICES), [None; ROWS]);
        if previous
            .as_ref()
            .is_some_and(|view| view.route == route && !route.input)
        {
            old.map(|choice| {
                choice.map(|mut choice| {
                    if choice.kind == ROW_SWITCH {
                        choice.position =
                            crate::motion::switch_position(choice.track, choice.checked);
                    }
                    choice
                })
            })
        } else {
            [None; ROWS]
        }
    };
    #[cfg(chaos_target_generated)]
    if let Some(previous) = previous.as_ref().filter(|view| !view.route.input) {
        let y = platform::list_scroll_y(previous.content);
        let legacy_redraw = previous.route == route
            && page.is_some_and(|(module, _)| module.directory);
        if let Some(list) = previous.list {
            remember_list(previous.route, list, y);
        } else if !legacy_redraw {
            let slot = previous.route.reading_slot();
            READING[slot] = Some((previous.route, y));
        } else {
            READING[route.reading_slot()] = None;
        }
    }
    INPUT_SUBMIT = ptr::null_mut();
    KEYBOARD_EDIT_PENDING=false;
    cards::clear_masked();
    (*ptr::addr_of_mut!(KEYBOARD_SCROLL)).capture(&components::keyboard_backend());
    CLOCK = ptr::null_mut();
    #[cfg(chaos_target_generated)]
    let mut retired = transition::Retired::take();
    #[cfg(chaos_target_generated)]
    if departure.is_none() {
        let retain = previous.as_ref().is_some_and(|view| {
            !view.route.input
                && !route.input
                && !crate::motion::reduced_motion()
                && (view.route.owner == route.owner
                    || view.route.owner.is_none()
                    || (route.owner.is_none()
                        && (0..COUNT).any(|index| {
                            active_pages(index)
                                .is_some_and(|(_, owner)| Some(owner) == view.route.owner)
                        })))
        });
        if !retain { retired.discard(); }
    }
    #[cfg(not(chaos_target_generated))]
    {
        if !SURFACE.is_null() { platform::lvx_object_delete(SURFACE); }
        release_image();
    }
    CONFIRMATION=None;
    NAVIGATE=None;
    let b = components::backend();
    #[cfg(chaos_target_generated)]
    {
        PAGE_LAYER = transition::Body::create(ROOT);
        SURFACE = PAGE_LAYER.map_or(ptr::null_mut(), |layer| layer.canvas);
    }
    #[cfg(not(chaos_target_generated))]
    { SURFACE = chaos_ui::page_surface(&b, ROOT); }
    if SURFACE.is_null() {
        return;
    }
    let number = STACK[DEPTH];
    let title = match page {
        Some((resident, _)) => text((resident.title)(number), 128).unwrap_or("功能\0".as_bytes()),
        #[cfg(chaos_target_generated)]
        None if extension::selected() => extension::title(),
        #[cfg(chaos_target_generated)]
        None => editor::title(),
        #[cfg(not(chaos_target_generated))]
        None => "更多\0".as_bytes(),
    };
    #[cfg(chaos_target_generated)]
    let body = if route.input { None } else { transition::Body::create(SURFACE) };
    #[cfg(chaos_target_generated)]
    let content = match body {
        Some(body) => body.list(),
        None => crate::core_pages::scrolling_body(SURFACE),
    };
    #[cfg(not(chaos_target_generated))]
    let content = crate::core_pages::scrolling_body(SURFACE);
    if content.is_null() {
        return;
    }
    let header = if route.input { input_header(SURFACE) } else {
        components::titled_header(SURFACE, title, back)
    };
    if route.input && crate::cube_input::editor() != chaos_ui::KeyboardEditor::Dialog {
        INPUT_SUBMIT = header.action;
    }
    CLOCK_PAINT.reset();
    CLOCK = header.clock;
    clock();
    let top = ui::HEADER_H;

    #[cfg(chaos_target_generated)]
    let mut window = None;
    let (list, list_navigation) = if let Some((resident, owner)) = page {
        ACTIONS = [None; 96];
        RENDER = Some(Render {
            owner,
            #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
            changing_page,
            content,
            title: header.title,
            directory: resident.directory,
            count: 0,
            content_top: top,
            y: top + 6,
            keyboard:false,
            composer: ptr::null_mut(),
            list: None,
            list_navigation: None,
            #[cfg(chaos_target_generated)]
            previous_choices,
            #[cfg(chaos_target_generated)]
            window: None,
        });
        let api = file_ui(owner, content);
        DELETE_PERMIT = file_permit;
        let status = (resident.render)(number, ptr::addr_of!(api).cast());
        #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
        {
            platform::p67_apps::finish_render();
            #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
            if status == 0 {
                provider_route::rendered();
            }
        }
        let frame = ptr::replace(ptr::addr_of_mut!(RENDER), None).unwrap();
        DELETE_PERMIT = None;
        if let Some(mode) = NAVIGATE {
            if mode == 3 {
                #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
                if provider_route::close() {
                    return;
                }
                SELECTED = None;
                if FROM_MANAGER {
                    FROM_MANAGER = false;
                    platform::activity_page_back();
                    return;
                }
            } else if mode == 2 {
                DEPTH = 0;
                STACK[0] = 0;
            } else if DEPTH > 0 {
                DEPTH -= 1;
            }
            DIRTY = true;
            schedule_repaint();
            // A redirect is an intermediate render. Preserve the destination's
            // saved reading position for the next repaint.
            return;
        }
        let mut y = frame.y;
        if status != 0 {
            chaos_ui::section_heading(&b, content, y, "页面读取失败\0".as_bytes());
            y += 48;
        }
        let _spacer = chaos_ui::list_spacer(&b, content, y, 20);
        #[cfg(chaos_target_generated)]
        if status == 0 {
            window = frame.window.map(|mut w| {
                w.spacer = _spacer;
                w
            });
        }
        if status == 0 { (frame.list, frame.list_navigation) } else { (None, None) }
    } else {
        #[cfg(chaos_target_generated)]
        if extension::selected() {
            extension::fallback(&b,content,top+6);
        } else {
            editor::render(&b, content, top);
        }
        #[cfg(not(chaos_target_generated))]
        {
            chaos_ui::section_heading(&b, content, top + 6, "工具\0".as_bytes());
            let mut y = top + 56;
            for (index, callback) in CLICK.iter().copied().take(COUNT).enumerate() {
                if crate::cube_input::managed_only(index) {continue;}
                if let Some((module, _)) = active_pages(index) {
                    let title = text((module.title)(0), 128).unwrap_or("功能\0".as_bytes());
                    let (_, height) = chaos_ui::wrapping_action_card(
                        &b, content, y, title, Some(callback),
                    );
                    y += height + 8;
                }
            }
            if y == top + 56 {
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
        (None, None)
    };
    #[cfg(chaos_target_generated)]
    if !route.input {
        let y = match list {
            Some(list) => bookmark_y(route, list),
            None => READING[route.reading_slot()].filter(|&(saved, _)| saved == route)
                .map(|(_, y)| y),
        };
        if let Some(y) = y.filter(|&y| y > 0) {
            platform::list_scroll_to_y(content, y);
        }
    }
    #[cfg(chaos_target_generated)]
    if let Some(departure) = departure {
        keyboard_motion::return_to(departure, retired, SURFACE);
    } else if let Some(previous) = previous.filter(|view| {
        !route.input && !view.route.input
            && (view.route != route
                || matches!((view.list, list), (Some(old), Some(new)) if old != new))
    }) {
        let confirmation = matches!(CONFIRMATION, Some(_));
        let previous_key = transition::Key { route: previous.route, list: previous.list };
        let next_key = transition::Key { route, list };
        // A route owns its header as well as the list, including when a
        // Cube pushes another one of its own pages. Only a collection
        // change within the very same route can keep the header stationary.
        if was_confirmation != confirmation || previous.route != route {
            let forward = if was_confirmation != confirmation { confirmation }
                else if route.owner.is_none() && previous.route.owner.is_none() { editing_cards }
                else { route.owner.is_some() && (previous.route.owner.is_none() || route.depth>=previous.route.depth) };
            transition::start_page(retired, previous_key, next_key, forward, interrupted);
        } else if matches!((previous.list, list), (Some(old), Some(new)) if old.same_collection(new))
        {
            components::refresh_content(SURFACE);
        } else if let (Some(outgoing), Some(incoming)) = (previous.body, body) {
            let forward = previous.list_navigation.zip(list_navigation)
                .is_none_or(|(old, new)| new.depth >= old.depth);
            transition::start_body(retired, previous_key, next_key, outgoing, incoming, forward, interrupted);
        }
    }
    PRESENTED = Some(Presented { route, content, list, list_navigation,
        #[cfg(chaos_target_generated)]
        body,
        #[cfg(chaos_target_generated)]
        window,
    });
    #[cfg(chaos_target_generated)]
    keyboard_motion::finish_render();
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    status_rows::resume();
}

unsafe extern "C" fn back(event: *mut c_void) {
    #[cfg(chaos_target_generated)]
    if transition::active() && !crate::motion::in_tree(platform::motion_event_object(event), SURFACE) {
        return;
    }
    if clicked(event) && !back_within_tools() {
        ui::back_clicked(event);
    }
}

/// Only preview a host pop when Back can actually leave this activity.
/// A directory can have its own parent action even on the module's page zero.
#[cfg(chaos_target_generated)]
pub(crate) unsafe fn can_drag_to_parent() -> bool {
    if !VISIBLE || DIRTY || DEPTH != 0 || !FROM_MANAGER || transition::active()
        || editor::active() || keyboard_motion::closing() || matches!(INPUT_RETURN, Some(_))
        || matches!(CONFIRMATION, Some(_)) || matches!(DELETE_PERMIT, Some(_))
    {
        return false;
    }
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    if provider_route::owns_back() {
        return false;
    }
    let Some((_, owner)) = SELECTED.and_then(active_pages) else {
        return false;
    };
    (&*ptr::addr_of!(PRESENTED)).as_ref().is_some_and(|view| {
        view.route.owner == Some(owner) && view.route.depth == 0 && !view.route.input
            && view.route.page == STACK[0]
            && view.list_navigation.and_then(|list| list.back_action).is_none()
    })
}

/// Step back within the Tools activity, without dispatching a firmware event.
pub(crate) unsafe fn back_within_tools() -> bool {
    if !VISIBLE { return false; }
    #[cfg(chaos_target_generated)]
    if keyboard_motion::queue_back() { return true; }
    DELETE_PERMIT=None;
    if matches!(INPUT_RETURN,Some(_)) {
        if CANDIDATES_OPEN {
            CANDIDATES_OPEN = false;
            DIRTY = true;
            schedule_repaint();
            return true;
        }
        if DIALOG_OPTIONS {
            DIALOG_OPTIONS = false;
            DIRTY = true;
            schedule_repaint();
            return true;
        }
        crate::cube_input::cancel();
        input_routes();
        schedule_repaint();
        return true;
    }
    if matches!(SELECTED, None) {
        #[cfg(chaos_target_generated)]
        if editor::active() { editor::finish(); return true; }
        return false;
    }
    if let Some(action) = (&*ptr::addr_of!(PRESENTED)).as_ref()
        .and_then(|view| view.list_navigation).and_then(|list| list.back_action)
    {
        if !DIRTY {
            if let Some((module, owner)) = SELECTED.and_then(active_pages) {
                if dispatch_action(module, owner, action, None, false) { return true; }
            }
        } else {
            return true;
        }
    }
    #[cfg(any(chaos_scoped_files, chaos_n67_scoped_files))]
    deferred::invalidate();
    cards::cancel_masked();
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    if provider_route::restore() {
        return true;
    }
    if DEPTH == 0 {
        // A provider's folder hierarchy lives inside page zero. Only leave
        // for the manager after the provider has no local Back action.
        if FROM_MANAGER { return false; }
        SELECTED = None;
    } else {
        DEPTH -= 1;
    }
    DIRTY = true;
    schedule_repaint();
    true
}

unsafe fn clicked(event: *mut c_void) -> bool {
    VISIBLE && crate::core_pages::clicked(event)
}

unsafe extern "C" fn click<const INDEX: usize>(event: *mut c_void) {
    dispatch_click(INDEX, event);
}

#[cfg(chaos_target_generated)]
pub(crate) fn has_tool(index: usize) -> bool { active_pages(index).is_some() }

#[cfg(chaos_target_generated)]
pub(crate) unsafe fn with_tool_title(index: usize, render: impl FnOnce(&[u8])) {
    if let Some((module, _)) = active_pages(index) {
        render(text((module.title)(0), 128).unwrap_or("功能\0".as_bytes()));
    }
}

fn active_pages(index: usize) -> Option<(crate::cube_abi::Pages, u32)> {
    let (module, owner) = unsafe { cube_runtime::active(index) }?;
    Some((module.pages?, owner))
}

/// Called by the Core manager on the native UI owner, outside module callbacks.
pub(crate) unsafe fn open_module(index: usize) {
    if cube_runtime::is_ui_owner() && active_pages(index).is_some() && crate::app::registered() {
        #[cfg(chaos_target_generated)]
        if crate::navigation::open_module(index) { return; }
        prepare_opening(index);
        crate::core_pages::open(crate::core_pages::TOOLS_ID);
    }
}

pub(crate) unsafe fn prepare_opening(index: usize) {
    OPENING = Some(index);
}

#[inline(never)]
unsafe fn dispatch_click(action_index: usize, event: *mut c_void) {
    if !clicked(event) {return;}
    #[cfg(chaos_target_generated)]
    if keyboard_motion::closing()
        || transition::active() && !crate::motion::in_tree(platform::motion_event_object(event), SURFACE)
    {
        return;
    }
    // While waiting for the deferred repaint, the visible key objects and their
    // action table are still alive. Accept further scalar/backspace events from
    // that same keyboard, preserving input order. Candidate and layout actions
    // stay blocked until repaint, so stale candidates cannot choose a new word.
    let editing=cards::masked_edit(action_index) || action_index>=ROWS && action_index<96
        && matches!(INPUT_RETURN,Some(_))
        && ACTIONS[action_index].is_some_and(keyboard_edit_action);
    if DIRTY && !(editing && KEYBOARD_EDIT_PENDING) {return;}
    if (ROWS..96).contains(&action_index) && matches!(INPUT_RETURN,Some(_)) {
        match ACTIONS[action_index] {
            Some(chaos_ui::KEYBOARD_CANDIDATE_TOGGLE) => {
                CANDIDATES_OPEN = !CANDIDATES_OPEN;
                DIALOG_OPTIONS = false;
                DIRTY = true;
                schedule_repaint();
                return;
            }
            Some(key) if (chaos_ui::KEYBOARD_CANDIDATE_BASE..=267).contains(&key) => {
                CANDIDATES_OPEN = false;
                KEYBOARD_SCROLL.candidate_view = ptr::null_mut();
                KEYBOARD_SCROLL.candidates = 0;
            }
            Some(chaos_ui::KEYBOARD_CANDIDATE_PREVIOUS | chaos_ui::KEYBOARD_CANDIDATE_NEXT) => {
                KEYBOARD_SCROLL.candidates = 0;
            }
            _ => {}
        }
    }
    let Some(index) = SELECTED else {
        #[cfg(chaos_target_generated)]
        if editor::active() || !crate::cards::offers(action_index,crate::cards::Section::More) {
            return;
        }
        if active_pages(action_index).is_some() {
            READING[0] = None;
            SELECTED = Some(action_index);
            STACK[0] = 0;
            DEPTH = 0;
            DIRTY = true;
            schedule_repaint();
        }
        return;
    };
    if action_index >= 96 {
        return;
    }
    if let (Some((module, owner)), Some(action)) =
        (active_pages(index), ACTIONS[action_index])
    {
        let permit = match CONFIRMATION {
            Some(confirmation)
                if confirmation.owner == owner
                    && confirmation.action == action
                    && confirmation.button == action_index =>
            {
                Some(confirmation)
            }
            _ => None,
        };
        dispatch_action(module, owner, action, permit, editing);
    }
}

unsafe fn dispatch_action(module: crate::cube_abi::Pages, owner: u32, action: u16,
    permit: Option<Confirmation>, editing: bool) -> bool
{
    EVENT = Some((owner, module.count));
    DELETE_PERMIT = permit;
    NEXT_PAGE = None;
    REDRAW = false;
    let result = (module.event)(STACK[DEPTH], u32::from(action));
    EVENT = None;
    KEYBOARD_EDIT_PENDING = editing && result == 0 && REDRAW && matches!(NEXT_PAGE, None);
    if result != 0 || !REDRAW || matches!(NEXT_PAGE, Some(_))
        || DELETE_PERMIT.is_some_and(|p| p.path[0] == 0)
    {
        DELETE_PERMIT = None;
    }
    if result == 0 {
        if let Some(page) = NEXT_PAGE {
            DEPTH += 1;
            READING[DEPTH] = None;
            STACK[DEPTH] = page;
            DIRTY = true;
        }
        DIRTY |= REDRAW;
    }
    input_routes();
    schedule_repaint();
    result == 0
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
    // The prefix is already mounted on the retained scrolling surface.
    #[cfg(chaos_target_generated)]
    if scrolling::refilling() && frame.window.is_none() { return parent; }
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
    #[cfg(chaos_target_generated)]
    if let Some(window) = &mut frame.window {
        if flags & !(ROW_INFO | ROW_MARQUEE | ROW_WRAP | ROW_LINK) != 0 { return 0; }
        let value = if subtitle.is_null() { b"\0" as &[u8] } else {
            let Some(value) = text(subtitle, chaos_ui::INFO_CARD_TEXT_BYTES) else { return 0; };
            value
        };
        let key = (flags & ROW_INFO == 0).then_some(action as u16);
        let surface = window.add(frame.content, &mut frame.y, title, value, key);
        frame.count += 1;
        return surface;
    }
    let button = if flags & (ROW_INFO | ROW_TEXT) == 0 {
        Some(CLICK[frame.count])
    } else {
        None
    };
    let surface = if flags & ROW_MENU != 0 {
        if flags & !(ROW_MENU | ROW_INFO | ROW_LINK) != 0 || !subtitle.is_null() { return 0; }
        let (card, height) = chaos_ui::menu_action_card(&b, frame.content, frame.y, title, button);
        frame.y += height + gap(10);
        card
    } else if flags & ROW_PRIMARY != 0 {
        if flags & !(ROW_PRIMARY | ROW_INFO | ROW_LINK) != 0 || !subtitle.is_null() { return 0; }
        let card = chaos_ui::action_card_with_background(
            &b, frame.content, frame.y, 106, title, chaos_ui::THEME.accent, button,
        );
        frame.y += 106 + gap(8);
        card
    } else if flags & ROW_HEADING != 0 {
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
        let checked = flags & ROW_CHECKED != 0;
        let (surface, mark) = chaos_ui::radio_card_parts(
            &b,
            frame.content,
            frame.y,
            title,
            checked,
            button,
        );
        #[cfg(chaos_target_generated)]
        if button.is_some() {
            if let Some(mark) = mark.filter(|_| {
                previous_choice(frame, action, ROW_RADIO).is_some_and(|choice| !choice.checked)
            }) {
                components::radio_to(mark, true);
            }
            CHOICES[frame.count] = Some(Choice { action: action as u16,
                kind: ROW_RADIO, checked, track: ptr::null_mut(), position: 0 });
        }
        #[cfg(not(chaos_target_generated))]
        let _ = mark;
        frame.y += chaos_ui::radio_card_height(title)+gap(10);
        surface
    } else if flags & ROW_SWITCH != 0 {
        let checked = flags & ROW_CHECKED != 0;
        let (toggle, height) = if flags & ROW_WRAP != 0 {
            let Some(row) = chaos_ui::wrapping_toggle_card(
                &b, frame.content, frame.y, title, checked, button,
            ) else { return 0; };
            row
        } else {
            (chaos_ui::toggle_card(&b, frame.content, frame.y, title, checked, button), 106)
        };
        #[cfg(chaos_target_generated)]
        if let Some(switch) = toggle.switch.as_ref().filter(|_| button.is_some()) {
            if let Some(choice) = previous_choice(frame, action, ROW_SWITCH) {
                components::restore_switch(switch, choice.position);
            }
            CHOICES[frame.count] = Some(Choice { action: action as u16,
                kind: ROW_SWITCH, checked, track: switch.track, position: 0 });
        }
        frame.y += height + gap(8);
        toggle.surface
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
        let (surface, height) = chaos_ui::wrapping_action_card(
            &b, frame.content, frame.y, title, button,
        );
        frame.y += height + gap(8);
        surface
    };
    ACTIONS[frame.count] = button.map(|_| action as u16);
    frame.count += 1;
    surface as u32
}

#[cfg(chaos_target_generated)]
fn previous_choice(frame: &Render, action: u32, kind: u32) -> Option<Choice> {
    let mut matches = frame.previous_choices.iter().flatten().filter(|choice|
        u32::from(choice.action) == action && choice.kind == kind);
    let choice = *matches.next()?;
    matches.next().is_none().then_some(choice)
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
    frame.y = frame.content_top + 6 + top_gap as i32;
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

unsafe extern "C" fn identify_list(owner: u32, low: u32, high: u32, offset: u32) -> i32 {
    if !cube_runtime::is_ui_owner() {
        return -13;
    }
    let Some(frame) = (&mut *ptr::addr_of_mut!(RENDER)).as_mut() else { return -13; };
    if frame.owner != owner || frame.keyboard {
        return -13;
    }
    if frame.list.is_some() {
        return -16;
    }
    frame.list = Some(ListIdentity { low, high, offset });
    0
}

unsafe extern "C" fn configure_list_navigation(owner: u32, depth: u32, back_action: u32) -> i32 {
    if !cube_runtime::is_ui_owner() { return -13; }
    let Some(frame) = (&mut *ptr::addr_of_mut!(RENDER)).as_mut() else { return -13; };
    if frame.owner != owner || frame.keyboard { return -13; }
    if frame.list_navigation.is_some() { return -16; }
    const MAX_DEPTH: u32 = DATA_RELATIVE_PATH_BYTES as u32;
    let Ok(action) = u16::try_from(back_action) else { return -22; };
    if depth > MAX_DEPTH || action != 0 && !(&*ptr::addr_of!(ACTIONS))[..ROWS].contains(&Some(action)) {
        return -22;
    }
    frame.list_navigation = Some(ListNavigation { depth, back_action: (action != 0).then_some(action) });
    0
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

#[cfg(not(chaos_target_generated))]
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

#[cfg(any(chaos_surface_services, chaos_p65, chaos_n67))]
mod theme_confirm;
#[cfg(any(chaos_surface_services, chaos_p65, chaos_n67))]
pub(crate) use theme_confirm::{theme_permit,theme_prompt};

unsafe extern "C" fn confirm_delete(owner:u32,path:*const u8,length:u32,action:u32)->i32 {
    let Ok(path)=file_path(owner,path,length) else {return -22;};
    let frame=(&mut *ptr::addr_of_mut!(RENDER)).as_mut().unwrap();
    if action>u16::MAX as u32 || frame.count>=ROWS || matches!(CONFIRMATION,Some(_)) {return -22;}
    let mut value=Confirmation {owner,path:[0;DATA_RELATIVE_PATH_BYTES],length:path.len(),action:action as u16,button:frame.count};
    value.path[..path.len()].copy_from_slice(path);
    CONFIRMATION=Some(value);
    chaos_ui::delete_confirmation(&components::backend(),&components::image_backend(),SURFACE,
        crate::components::asset!("delete_confirm.bin").as_ptr().cast(),
        crate::components::asset!("delete_symbol.bin").as_ptr().cast(),Some(CLICK[frame.count]));
    ACTIONS[frame.count]=Some(action as u16);frame.count+=1;
    // Filename/path is live content below the Figma prompt, making the exact
    // target reviewable even when multiple files have similar names.
    let mut absolute=[0;DATA_RELATIVE_PATH_BYTES+7];
    absolute[..6].copy_from_slice(b"/data/");absolute[6..6+path.len()].copy_from_slice(path);
    if let Some(text)=chaos_ui::wrap_text(&absolute,12) {
        chaos_ui::label(&components::backend(),SURFACE,chaos_ui::LabelSpec {text:text.as_bytes(),size:24,x:20,y:354,..Default::default()});
        frame.y=frame.content_top+274+i32::from(text.lines)*32+20;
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
        INPUT_SUBMIT = ptr::null_mut();
        if let Some(saved)=ptr::replace(ptr::addr_of_mut!(INPUT_RETURN),None) {
            CANDIDATES_OPEN = false;
            DIALOG_COLLAPSED = false;
            DIALOG_OPTIONS = false;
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
            CANDIDATES_OPEN = false;
            DIALOG_COLLAPSED = false;
            DIALOG_OPTIONS = false;
            INPUT_RETURN=Some(InputReturn {selected:SELECTED,stack:STACK,depth:DEPTH});
            SELECTED=Some(index);DEPTH=0;STACK[0]=page;DIRTY=true;
        } else {crate::cube_input::abandon();}
    }
}

// Rebuild after dispatch so LVGL can finish using the key or row it hit.
unsafe fn schedule_repaint() {
    if VISIBLE && DIRTY && REPAINT_TIMER.is_null() {
        REPAINT_TIMER = platform::lv_timer_create(repaint_tick, crate::core_pages::DISPATCH_MS, ptr::null_mut());
    }
}

unsafe extern "C" fn repaint_tick(timer: *mut c_void) {
    if !timer.is_null() && timer == REPAINT_TIMER {
        cancel_repaint();
        repaint();
    }
}

unsafe fn cancel_repaint() {
    #[cfg(any(chaos_scoped_files, chaos_n67_scoped_files))]
    deferred::cancel();
    #[cfg(chaos_target_generated)]
    scrolling::cancel();
    let timer = ptr::replace(ptr::addr_of_mut!(REPAINT_TIMER), ptr::null_mut());
    if !timer.is_null() {
        platform::lv_timer_del(timer);
    }
}

macro_rules! keyboard_icon {
    ($name:literal) => { crate::components::asset!("keyboard_", $name, ".bin").as_ptr().cast() };
}

#[cfg(feature = "display-432x514")]
unsafe fn input_header(surface: *mut c_void) -> chaos_ui::PageHeader {
    let editor = crate::cube_input::editor();
    let dialog = editor == chaos_ui::KeyboardEditor::Dialog;
    let left: chaos_ui::HeaderAction = if dialog && !DIALOG_COLLAPSED {
        (keyboard_icon!("collapse"), toggle_keyboard)
    } else {
        (crate::components::asset!("nav_back.bin").as_ptr().cast(), back)
    };
    let right: chaos_ui::HeaderAction = if dialog {
        (keyboard_icon!("more"), dialog_options)
    } else {
        (keyboard_icon!("confirm"), submit_keyboard)
    };
    components::header_backdrop(surface);
    chaos_ui::watch_header(&components::backend(), &components::image_backend(), surface,
        editor.title(), left, Some(right))
}

#[cfg(not(feature = "display-432x514"))]
unsafe fn input_header(surface: *mut c_void) -> chaos_ui::PageHeader {
    use chaos_ui::KeyboardEditor;
    let editor = crate::cube_input::editor();
    let b = components::backend();
    let overlay = ui::overlay_backend();
    let images = components::image_backend();
    if editor == KeyboardEditor::Dialog {
        components::header_backdrop(surface);
        ui::add_image(surface, if DIALOG_COLLAPSED { crate::components::asset!("nav_back.bin") }
            else { crate::components::asset!("keyboard_collapse.bin") }, 6, 6);
        let header = chaos_ui::titled_header(&b, &overlay, surface, editor.title(),
            if DIALOG_COLLAPSED { back } else { toggle_keyboard });
        chaos_ui::keyboard_header_action(&b, &images, &overlay, surface, 258, keyboard_icon!("more"), dialog_options);
        header
    } else {
        let mut header = components::titled_header(surface, editor.title(), back);
        header.action = chaos_ui::keyboard_header_action(&b, &images, &overlay, surface, 258, keyboard_icon!("confirm"), submit_keyboard);
        header
    }
}

unsafe fn input_button_clicked(event: *mut c_void) -> bool {
    if !clicked(event) || matches!(INPUT_RETURN, None) { return false; }
    #[cfg(chaos_target_generated)]
    if keyboard_motion::closing() || !crate::motion::in_tree(platform::motion_event_object(event), SURFACE) {
        return false;
    }
    true
}

unsafe extern "C" fn toggle_keyboard(event: *mut c_void) {
    if input_button_clicked(event) {
        CANDIDATES_OPEN = false;
        DIALOG_COLLAPSED = !DIALOG_COLLAPSED;
        DIALOG_OPTIONS = false;
        DIRTY = true;
        schedule_repaint();
    }
}

unsafe extern "C" fn dialog_options(event: *mut c_void) {
    if input_button_clicked(event) {
        CANDIDATES_OPEN = false;
        DIALOG_OPTIONS = !DIALOG_OPTIONS;
        DIRTY = true;
        schedule_repaint();
    }
}

unsafe extern "C" fn cancel_dialog(event: *mut c_void) {
    if input_button_clicked(event) {
        DIALOG_OPTIONS = false;
        back_within_tools();
    }
}

unsafe extern "C" fn switch_dialog_language(event: *mut c_void) {
    if input_button_clicked(event) {
        DIALOG_OPTIONS = false;
        if let Some((module, owner)) = SELECTED.and_then(active_pages) {
            dispatch_action(module, owner, chaos_ui::KEYBOARD_LANGUAGE, None, false);
        }
    }
}

unsafe extern "C" fn submit_keyboard(event: *mut c_void) {
    if !clicked(event) || matches!(INPUT_RETURN, None) || INPUT_SUBMIT.is_null()
        || DIRTY && !KEYBOARD_EDIT_PENDING { return; }
    #[cfg(chaos_target_generated)]
    if keyboard_motion::closing() || platform::motion_event_object(event) != INPUT_SUBMIT { return; }
    if let Some((module, owner)) = SELECTED.and_then(active_pages) {
        // Numeric-only panels in already installed providers accept HIDE only.
        let action = match crate::cube_input::editor() {
            chaos_ui::KeyboardEditor::Numeric { .. } => chaos_ui::KEYBOARD_HIDE,
            _ => chaos_ui::KEYBOARD_ENTER,
        };
        dispatch_action(module, owner, action, None, true);
    }
}

#[cfg(chaos_target_generated)]
pub(crate) unsafe extern "C" fn keyboard_scroll_changed(event: *mut c_void) {
    let viewport = platform::motion_event_object(event);
    (&*ptr::addr_of!(KEYBOARD_SCROLL)).follow_scroll(
        &components::backend(), &components::keyboard_backend(), viewport, crate::motion::reduced_motion());
}

unsafe extern "C" fn keyboard(owner:u32,mode:u32)->i32 {draw_keyboard(owner,mode,&[],0)}
#[repr(C)]
struct CandidateBar {size:u32,count:u32,words:[[u8;49];12]}
unsafe extern "C" fn chinese_keyboard(owner:u32,candidates:*const CandidateBar)->i32 {
    candidate_page(owner,candidates,0)
}

unsafe extern "C" fn candidate_page(
    owner: u32,
    candidates: *const CandidateBar,
    flags: u32,
) -> i32 {
    if flags & !3 != 0 {
        return -22;
    }
    if !cube_runtime::is_ui_owner() {
        return -13;
    }
    if candidates.is_null() || !candidates.is_aligned() {
        return -22;
    }
    let bar = &*candidates;
    if bar.size != mem::size_of::<CandidateBar>() as u32 || bar.count > 12 {
        return -22;
    }
    let mut values: [&[u8]; 12] = [b"\0"; 12];
    for (index, word) in bar.words.iter().take(bar.count as usize).enumerate() {
        let Some(end) = word.iter().position(|byte| *byte == 0) else {
            return -22;
        };
        if end == 0
            || str::from_utf8(&word[..end]).is_err()
            || word[..end].iter().any(u8::is_ascii_control)
        {
            return -22;
        }
        values[index] = &word[..=end];
    }
    draw_keyboard(owner, 3, &values[..bar.count as usize], flags)
}
unsafe fn configure_candidate_list(list: *mut c_void) {
    platform::lv_obj_set_scroll_dir(list,platform::LV_DIR_VER);
    platform::lv_obj_set_scrollbar_mode(list,platform::LV_SCROLLBAR_MODE_OFF);
    #[cfg(chaos_target_generated)]
    {
        crate::scroll_indicator::attach(list);
        crate::scroll_indicator::resize(list, 170);
    }
}

unsafe fn draw_keyboard(owner:u32,mode:u32,candidates:&[&[u8]],flags:u32)->i32 {
    if !cube_runtime::is_ui_owner() {return -13;}
    let Some(index)=SELECTED else{return -22;};
    if !crate::cube_input::managed_only(index) || matches!(INPUT_RETURN,None) || mode>4 {return -22;}
    if mode==4 && crate::cube_input::kind(owner)!=1 {return -22;}
    let Some(frame)=(&mut *ptr::addr_of_mut!(RENDER)).as_mut() else{return -22;};
    if frame.owner!=owner || frame.keyboard {return -22;}
    frame.keyboard=true;
    let b=components::backend();
    // The editor scrolls under the header. Its viewport ends at the keyboard.
    let height = if mode == 4 { chaos_ui::NUMERIC_KEYBOARD_HEIGHT } else { chaos_ui::TEXT_KEYBOARD_HEIGHT };
    let viewport_height = ui::SCREEN_H - height;
    (b.object_set_size)(frame.content, ui::SCREEN_W, viewport_height);
    #[cfg(chaos_target_generated)]
    crate::scroll_indicator::resize(frame.content, viewport_height);
    let icons = chaos_ui::KeyboardIcons { candidates: keyboard_icon!("candidates"),
        shift: keyboard_icon!("shift"), caps: keyboard_icon!("caps"),
        backspace: if mode == 4 { keyboard_icon!("numeric_delete") } else { keyboard_icon!("backspace") },
        space: keyboard_icon!("space"), english: keyboard_icon!("english") };
    let mut slot = ROWS;
    let bind = |key| {
        if slot >= CLICK.len() { return None; }
        ACTIONS[slot] = Some(key);
        let cb = CLICK[slot];
        slot += 1;
        Some(cb)
    };
    if mode != 3 || candidates.is_empty() { CANDIDATES_OPEN = false; }
    let images = components::image_backend();
    let keys = components::keyboard_backend();
    let root = if CANDIDATES_OPEN {
        chaos_ui::keyboard_candidate_page(&b,&images,&keys,SURFACE,viewport_height,candidates,
            flags & 1 != 0, flags & 2 != 0, configure_candidate_list,bind)
    } else if mode==4 {
        chaos_ui::numeric_keyboard_panel(&b,&images,&keys,SURFACE,viewport_height,icons.backspace,bind)
    } else {
        chaos_ui::keyboard_panel_stateful(&b,&images,&keys,SURFACE,viewport_height,
            match mode {0=>chaos_ui::KeyLayout::Lower,1=>chaos_ui::KeyLayout::Upper,2=>chaos_ui::KeyLayout::Symbols,_=>chaos_ui::KeyLayout::Chinese},icons,
            candidates,&mut *ptr::addr_of_mut!(KEYBOARD_SCROLL),bind)
    };
    if root.is_null() { return -12; }
    #[cfg(chaos_target_generated)]
    {
        // Keep native gestures and overscroll inside the keyboard subtree.
        // The editor and title bar are siblings and still handle Back.
        const GESTURE_BUBBLE: u32 = 0x8000;
        const SCROLL_CHAIN_HOR: u32 = 1 << 8;
        platform::lv_obj_clear_flag(root, GESTURE_BUBBLE | SCROLL_CHAIN_HOR);
        keyboard_motion::attach(SURFACE, root, frame.content, frame.composer, viewport_height, DIALOG_COLLAPSED);
    }
    0
}

fn keyboard_edit_action(action:u16)->bool {
    (32..=126).contains(&action) || action==chaos_ui::KEYBOARD_BACKSPACE
        || action==chaos_ui::KEYBOARD_ENTER || action>267 // Unicode symbols; 256..267 are candidate selections.
}
unsafe extern "C" fn input_preview(owner: u32, committed: *const u8, composing: *const u8) -> i32 {
    if !cube_runtime::is_ui_owner() {
        return -13;
    }
    let Some(frame) = (&mut *ptr::addr_of_mut!(RENDER)).as_mut() else {
        return -22;
    };
    if frame.owner != owner || frame.count >= ROWS || frame.keyboard {
        return -22;
    }
    let Some(committed) = text(committed, 512) else {
        return -22;
    };
    let composing = if composing.is_null() {
        None
    } else {
        let Some(value) = text(composing, 32) else {
            return -22;
        };
        Some(value)
    };
    if matches!(INPUT_RETURN, None) {
        return -22;
    }
    let b = components::backend();
    let editor = crate::cube_input::editor();
    let dialog = editor == chaos_ui::KeyboardEditor::Dialog;
    let prompt = (dialog && !DIALOG_OPTIONS && crate::cube_input::provider_demo())
        .then_some("需要帮忙的话，\n可以在这里发消息。\0".as_bytes());
    let parent = if dialog {
        frame.composer = chaos_ui::keyboard_composer(&b, SURFACE, frame.content, prompt);
        if frame.composer.is_null() { return -12; }
        frame.composer
    } else { frame.content };
    if !chaos_ui::keyboard_editor(&b, parent, editor, committed, composing, None, 0) {
        return -22;
    }
    if dialog {
        INPUT_SUBMIT = chaos_ui::keyboard_send_action(&b, &components::image_backend(), &components::keyboard_backend(),
            parent, 0, keyboard_icon!("send"), submit_keyboard);
        if DIALOG_COLLAPSED {
            (ui::overlay_backend().hit_create)(parent, 6, 0, chaos_ui::DIALOG_INPUT_WIDTH, 60, toggle_keyboard);
        }
        if DIALOG_OPTIONS {
            chaos_ui::action_pair(&b, frame.content, chaos_ui::KEYBOARD_EDITOR_TOP, "切换语言\0".as_bytes(),
                "取消输入\0".as_bytes(), Some(switch_dialog_language), Some(cancel_dialog));
        }
    }
    frame.y = match editor {
        chaos_ui::KeyboardEditor::Dialog => 228,
        chaos_ui::KeyboardEditor::Mixed => 224,
        chaos_ui::KeyboardEditor::Numeric { .. } => 201,
    };
    frame.count += 1;
    0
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
    // Refill keeps the original prefix and its button callbacks alive.
    #[cfg(chaos_target_generated)]
    if scrolling::refilling() && frame.window.is_none() { return 0; }
    if frame.count+2>CLICK.len() || left_action>65535 || right_action>65535 {return -22;}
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

#[cfg(any(chaos_scoped_files, chaos_n67_scoped_files))]
pub(crate) mod deferred {
    use super::*;
    static mut TIMER: *mut c_void = ptr::null_mut();
    static mut OWNER: u32 = 0;
    static mut SESSION: i32 = 0;
    pub(crate) unsafe fn session() -> i32 { SESSION }
    pub(super) unsafe fn invalidate() { SESSION = SESSION.wrapping_add(1) & i32::MAX; }

    pub(super) unsafe fn pending() -> bool { !TIMER.is_null() }
    pub(super) unsafe fn cancel() {
        let old = ptr::replace(ptr::addr_of_mut!(TIMER), ptr::null_mut());
        if !old.is_null() { platform::lv_timer_del(old); }
    }
    pub(crate) unsafe fn queue(owner: u32, delay: u32) -> i32 {
        if !visible_owner(owner) || !matches!(delay, 16 | 10000) { return -22; }
        cancel();
        OWNER = owner;
        TIMER = platform::lv_timer_create(step, delay, ptr::null_mut());
        if pending() { 0 } else { -12 }
    }
    unsafe extern "C" fn step(timer: *mut c_void) {
        if timer.is_null() || timer != TIMER { return; }
        cancel();
        if !DIRTY && visible_owner(OWNER) {
            if let Some((module, owner)) = SELECTED.and_then(active_pages) {
                dispatch_action(module, owner, u16::MAX, None, false);
            }
        }
    }
}

#[cfg(any(chaos_scoped_files, chaos_n67_scoped_files))]
pub(crate) mod scoped_confirm {
    use super::*;

    // Separate namespace from file paths, themes and application sets.
    const KEY: &[u8] = b"\0SCOPE";

    pub(crate) unsafe fn consume(owner: u32, action: u32) -> bool {
        ptr::replace(ptr::addr_of_mut!(DELETE_PERMIT), None).is_some_and(|p| {
            p.owner == owner && u32::from(p.action) == action && &p.path[..p.length] == KEY
        })
    }

    pub(crate) unsafe fn prompt(owner: u32, yes: u32, back: u32, question: &[u8]) -> i32 {
        let Some(frame) = (&mut *ptr::addr_of_mut!(RENDER)).as_mut() else {
            return -13;
        };
        if frame.owner != owner
            || frame.count != 0
            || frame.list_navigation.is_some()
            || matches!(CONFIRMATION, Some(_))
            || yes == back
            || !(1..65535).contains(&yes)
            || !(1..65535).contains(&back)
        {
            return -22;
        }
        let Some(text) = question.split_inclusive(|&b| b == 0).next() else {
            return -22;
        };
        if text.len() < 2
            || text.len() > 96
            || text.last() != Some(&0)
            || str::from_utf8(text).is_err()
        {
            return -22;
        }
        let mut permit = Confirmation {
            owner, path: [0; DATA_RELATIVE_PATH_BYTES], length: KEY.len(),
            action: yes as u16, button: 0,
        };
        permit.path[..KEY.len()].copy_from_slice(KEY);
        CONFIRMATION = Some(permit);
        frame.list_navigation = Some(ListNavigation { depth: 1, back_action: Some(back as u16) });
        chaos_ui::named_delete_confirmation(
            &components::backend(), &components::image_backend(), SURFACE,
            crate::components::asset!("delete_confirm.bin").as_ptr().cast(),
            crate::components::asset!("delete_symbol.bin").as_ptr().cast(),
            Some(CLICK[0]), text, 28,
        );
        ACTIONS[0] = Some(yes as u16);
        frame.count = 1;
        0
    }
}
