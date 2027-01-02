//! Native application registration for Chaos.
//!
//! Descriptor layouts are firmware ABIs. The v4 registry copies 84 bytes
//! and retains pointers to 168-byte page records. The 64/116-byte LVGL9
//! and 60/112-byte LVGL8 layouts remain independently checked below.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU16, Ordering};

use crate::homepage;
use crate::platform;

/// Registry key candidates, in preference order.
///
/// The launcher only scans ids inside a range the firmware accepts. 0xC8 and
/// 0xCD are both known-good from on-device testing of the old supervisor — but
/// 0xC8 is also the id a previously installed Chaos may still hold. A leftover
/// record makes `app_lookup` return non-null, and treating that as "we are
/// already registered" is exactly how a launcher entry ends up pointing at
/// callbacks that no longer exist: the icon is there, tapping it shows a blank
/// page. So the id is chosen at registration time from the first free slot.
#[cfg(chaos_manual_entry)]
use crate::generated_symbols::APP_ID_CANDIDATES;
// N67 3.1.190: the page manager's transition selector (0x0C44A1C8)
// calls the registry predicate at 0x0C44671C. IDs above 0x51 skip
// both animations, even when the page receives both ready callbacks.
// Use only free slots; 0x2D is the built-in voice app. Keep the old
// fallbacks so a full native range never prevents registration.
#[cfg(all(chaos_n67, not(chaos_manual_entry)))]
pub const APP_ID_CANDIDATES: [u16; 8] = [0x50, 0x4F, 0x4E, 0x4D, 0xCD, 0xC8, 0xCE, 0xCF];
#[cfg(not(any(chaos_n67, chaos_manual_entry)))]
pub const APP_ID_CANDIDATES: [u16; 4] = [0xCD, 0xC8, 0xCE, 0xCF];

static CHOSEN_APP_ID: AtomicU16 = AtomicU16::new(0);

/// The id actually registered, or 0 before registration.
pub fn app_id() -> u16 {
    CHOSEN_APP_ID.load(Ordering::Acquire)
}
/// Page index inside the app. The old supervisor numbers pages from 0 and the
/// launcher opens the app at page 0 — starting at 1 leaves the app with no
/// entry page at all, which shows up as a blank screen after tapping the icon.
pub const CHAOS_PAGE_ID: u16 = 0x0000;

pub type PageCreateFn =
    extern "C" fn(page: *mut c_void, root: *mut c_void, data: *mut c_void) -> i32;
pub type PageFn = extern "C" fn(page: *mut c_void) -> i32;

#[repr(C)]
pub struct LauncherAppDescriptor {
    /// Written by `app_install` with intrusive registry links after copying.
    pub registry_links: [u32; 2],
    #[cfg(chaos_p67_v4)]
    pub registry_owner: *const c_void,
    /// Deep-copied by `app_install`; required non-null.
    pub package_name: *const u8,
    /// Deep-copied when non-null; `load_app_info` rejects a zero here.
    pub launcher_icon_resource: *const u8,
    /// u16 registry key; duplicates are rejected by `app_install`.
    pub app_id: u16,
    /// bit2 = cannot be uninstalled.
    pub flags: u8,
    pub _reserved_19: u8,
    #[cfg(chaos_p67_v4)]
    pub registry_options: [u8; 4],
    pub owned_string_20: *const u8,
    pub owned_string_24: *const u8,
    pub launcher_metadata_callback: *const c_void,
    #[cfg(chaos_p67_v4)]
    pub _reserved_40: [u8; 20],
    #[cfg(not(any(chaos_lvgl8, chaos_p67_v4)))]
    pub _reserved_32: [u8; 16],
    #[cfg(chaos_lvgl8)]
    pub _reserved_32: [u8; 12],
    /// Assigned by `app_install`: the allocated page registry.
    pub page_registry: *const c_void,
    #[cfg(chaos_p67_v4)]
    pub _reserved_64: [u8; 12],
    #[cfg(not(chaos_p67_v4))]
    pub _reserved_52: [u8; 8],
    /// bit0 = hidden; cleared by `app_install` on success.
    pub hidden_flags: u8,
    #[cfg(chaos_p67_v4)]
    pub _reserved_77: [u8; 7],
    #[cfg(not(chaos_p67_v4))]
    pub _reserved_61: [u8; 3],
}

#[repr(C)]
#[cfg_attr(chaos_p67_v4, repr(align(8)))]
pub struct FirmwarePageDescriptor {
    pub parent_descriptor: *const c_void,
    pub _reserved_04: [u8; 12],
    pub page_name: *const u8,
    pub page_id: u16,
    pub app_id: u16,
    pub flags: u16,
    pub _reserved_26: [u8; 2],
    /// Registration initialises to INT_MAX.
    pub scheduler_deadline: i32,
    #[cfg(not(chaos_lvgl8))]
    pub scheduler_priority: i32,
    #[cfg(chaos_p67_v4)]
    pub _reserved_36: u32,
    pub async_destroy_state: u32,
    #[cfg(chaos_p67_v4)]
    pub page_options: u8,
    /// Registration defaults zero to 4.
    pub lifecycle_state: u8,
    /// Registration defaults zero to 4.
    pub layer: u8,
    /// Registration defaults zero to 2; quickapp uses 3.
    pub page_kind: u8,
    #[cfg(not(chaos_p67_v4))]
    pub _reserved_43: u8,
    #[cfg(chaos_p67_v4)]
    pub _reserved_48: u32,
    pub activity_context: *const c_void,
    pub root_object: *mut c_void,
    pub on_signal: *const c_void,
    pub runtime_default_56: *const c_void,
    pub _reserved_60: [u8; 4],
    pub registry_prev: *const c_void,
    pub registry_next: *const c_void,
    pub runtime_parent: *const c_void,
    /// Invoked as (page, root_object, start_data).
    pub on_create: Option<PageCreateFn>,
    #[cfg(chaos_p67_v4)]
    pub after_create: Option<PageCreateFn>,
    /// Invoked with page after the root exists.
    pub on_resume: Option<PageFn>,
    pub on_foreground_data: *const c_void,
    pub on_start: Option<PageFn>,
    pub on_pause: Option<PageFn>,
    pub on_stop: Option<PageFn>,
    /// Dispatched before the runtime deletes and clears root_object.
    pub on_ui_destroy: Option<PageFn>,
    pub extension_104: *const c_void,
    pub extension_108: *const c_void,
    #[cfg(not(chaos_p67_v4))]
    pub _reserved_112: [u8; 4],
    #[cfg(chaos_p67_v4)]
    pub runtime_tail: [u8; 44],
}

pub const PACKAGE_NAME: &[u8] = b"chaos\0";
pub const PAGE_NAME: &[u8] = b"chaos_main\0";
pub const DISPLAY_NAME: &[u8] = b"Chaos\0";
pub const LAUNCHER_ICON: &[u8] = concat!(env!("CHAOS_ASSET_DIR"), "/chaos_icon.bin\0").as_bytes();

/// The launcher calls this to obtain the app's display name. The descriptor
/// slot is +28 on the original layouts and +36 on P67 v4.
extern "C" fn chaos_display_name(#[cfg(chaos_p67_v4)] _app: *const LauncherAppDescriptor) -> *const u8 {
    DISPLAY_NAME.as_ptr()
}

// Every production ABI keeps independently checked descriptor boundaries.
#[cfg(all(target_pointer_width = "32", chaos_p67_v4))]
const _: () = {
    use core::mem::{align_of, offset_of, size_of};
    assert!(size_of::<LauncherAppDescriptor>() == 84);
    assert!(offset_of!(LauncherAppDescriptor, package_name) == 12);
    assert!(offset_of!(LauncherAppDescriptor, launcher_icon_resource) == 16);
    assert!(offset_of!(LauncherAppDescriptor, app_id) == 20);
    assert!(offset_of!(LauncherAppDescriptor, launcher_metadata_callback) == 36);
    assert!(offset_of!(LauncherAppDescriptor, page_registry) == 60);
    assert!(offset_of!(LauncherAppDescriptor, hidden_flags) == 76);
    assert!(size_of::<FirmwarePageDescriptor>() == 168);
    assert!(align_of::<FirmwarePageDescriptor>() == 8);
    assert!(offset_of!(FirmwarePageDescriptor, lifecycle_state) == 45);
    assert!(offset_of!(FirmwarePageDescriptor, activity_context) == 52);
    assert!(offset_of!(FirmwarePageDescriptor, root_object) == 56);
    assert!(offset_of!(FirmwarePageDescriptor, on_signal) == 60);
    assert!(offset_of!(FirmwarePageDescriptor, registry_next) == 76);
    assert!(offset_of!(FirmwarePageDescriptor, on_create) == 84);
    assert!(offset_of!(FirmwarePageDescriptor, after_create) == 88);
    assert!(offset_of!(FirmwarePageDescriptor, on_resume) == 92);
    assert!(offset_of!(FirmwarePageDescriptor, on_start) == 100);
    assert!(offset_of!(FirmwarePageDescriptor, on_pause) == 104);
    assert!(offset_of!(FirmwarePageDescriptor, on_stop) == 108);
    assert!(offset_of!(FirmwarePageDescriptor, on_ui_destroy) == 112);
};
#[cfg(all(target_pointer_width = "32", not(any(chaos_lvgl8, chaos_p67_v4))))]
const _: () = {
    assert!(core::mem::size_of::<LauncherAppDescriptor>() == 64);
    assert!(core::mem::size_of::<FirmwarePageDescriptor>() == 116);
    assert!(core::mem::offset_of!(LauncherAppDescriptor, page_registry) == 48);
    assert!(core::mem::offset_of!(LauncherAppDescriptor, hidden_flags) == 60);
    assert!(core::mem::offset_of!(FirmwarePageDescriptor, root_object) == 48);
    assert!(core::mem::offset_of!(FirmwarePageDescriptor, on_create) == 76);
    assert!(core::mem::offset_of!(FirmwarePageDescriptor, on_ui_destroy) == 100);
};
#[cfg(all(target_pointer_width = "32", chaos_lvgl8))]
const _: () = {
    assert!(core::mem::size_of::<LauncherAppDescriptor>() == 60);
    assert!(core::mem::size_of::<FirmwarePageDescriptor>() == 112);
    assert!(core::mem::offset_of!(LauncherAppDescriptor, page_registry) == 44);
    assert!(core::mem::offset_of!(LauncherAppDescriptor, hidden_flags) == 56);
    assert!(core::mem::offset_of!(FirmwarePageDescriptor, activity_context) == 40);
    assert!(core::mem::offset_of!(FirmwarePageDescriptor, root_object) == 44);
    assert!(core::mem::offset_of!(FirmwarePageDescriptor, on_signal) == 48);
    assert!(core::mem::offset_of!(FirmwarePageDescriptor, on_create) == 72);
    assert!(core::mem::offset_of!(FirmwarePageDescriptor, on_resume) == 76);
    assert!(core::mem::offset_of!(FirmwarePageDescriptor, on_ui_destroy) == 96);
};
#[cfg(all(target_pointer_width = "32", not(chaos_p67_v4)))]
const _: () = {
    assert!(core::mem::offset_of!(LauncherAppDescriptor, package_name) == 8);
    assert!(core::mem::offset_of!(LauncherAppDescriptor, launcher_icon_resource) == 12);
    assert!(core::mem::offset_of!(LauncherAppDescriptor, launcher_metadata_callback) == 28);
};
#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(core::mem::offset_of!(FirmwarePageDescriptor, page_name) == 16);
    assert!(core::mem::offset_of!(FirmwarePageDescriptor, page_id) == 20);
};

static REGISTERED: AtomicBool = AtomicBool::new(false);
static PAGE_LIVE: AtomicBool = AtomicBool::new(false);
static PAGE_BUILT: AtomicBool = AtomicBool::new(false);
static PAGE_ROOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

/// The manual, single-page build draws only during creation and retains no root.
///
/// The firmware has already stored root_object before this callback. Keeping
/// creation and mounting separate is our lifecycle policy: create records the
/// instance, resume mounts once, and UI destruction cancels its timers on full builds.
extern "C" fn chaos_on_create(page: *mut c_void, root: *mut c_void, _data: *mut c_void) -> i32 {
    #[cfg(all(feature = "cube-intake", chaos_target_generated))]
    let root = unsafe { crate::navigation::create(root) };
    #[cfg(chaos_manual_entry)]
    if !root.is_null() {
        // RW6 supplies the root during create. Children are owned by that root.
        unsafe { homepage::mount(root) };
    }
    #[cfg(not(chaos_manual_entry))]
    {
        PAGE_ROOT.store(root, Ordering::Release);
        PAGE_BUILT.store(false, Ordering::Release);
        PAGE_LIVE.store(true, Ordering::SeqCst);
    }
    let _ = page;
    0
}

#[cfg(not(chaos_manual_entry))]
extern "C" fn chaos_on_resume(page: *mut c_void) -> i32 {
    let _ = page;
    if !PAGE_BUILT.load(Ordering::Acquire) {
        let root = PAGE_ROOT.load(Ordering::Acquire);
        if !root.is_null() {
            unsafe { homepage::mount(root) };
            PAGE_BUILT.store(true, Ordering::Release);
        }
    } else {
        #[cfg(all(feature = "cube-intake", chaos_target_generated))]
        if unsafe { crate::navigation::resume() } { return 0; }
        unsafe { homepage::resume() };
    }
    0
}

#[cfg(not(chaos_manual_entry))]
extern "C" fn chaos_on_pause(_page: *mut c_void) -> i32 {
    #[cfg(all(feature = "cube-intake", chaos_target_generated))]
    if unsafe { crate::navigation::pause() } { return 0; }
    unsafe { homepage::pause() };
    0
}

#[cfg(not(chaos_manual_entry))]
extern "C" fn chaos_on_ui_destroy(page: *mut c_void) -> i32 {
    #[cfg(all(feature = "cube-intake", chaos_target_generated))]
    unsafe { crate::navigation::destroy() };
    unsafe { homepage::unmount() };
    PAGE_BUILT.store(false, Ordering::Release);
    PAGE_ROOT.store(core::ptr::null_mut(), Ordering::Release);
    PAGE_LIVE.store(false, Ordering::SeqCst);
    let _ = page;
    0
}

static mut APP_DESC: LauncherAppDescriptor = LauncherAppDescriptor {
    registry_links: [0, 0],
    #[cfg(chaos_p67_v4)]
    registry_owner: core::ptr::null(),
    package_name: PACKAGE_NAME.as_ptr(),
    launcher_icon_resource: LAUNCHER_ICON.as_ptr(),
    app_id: 0,
    flags: 0,
    _reserved_19: 0,
    #[cfg(chaos_p67_v4)]
    registry_options: [0; 4],
    owned_string_20: core::ptr::null(),
    owned_string_24: core::ptr::null(),
    launcher_metadata_callback: chaos_display_name as *const () as *const c_void,
    #[cfg(chaos_p67_v4)]
    _reserved_40: [0; 20],
    #[cfg(not(any(chaos_lvgl8, chaos_p67_v4)))]
    _reserved_32: [0; 16],
    #[cfg(chaos_lvgl8)]
    _reserved_32: [0; 12],
    page_registry: core::ptr::null(),
    #[cfg(chaos_p67_v4)]
    _reserved_64: [0; 12],
    #[cfg(not(chaos_p67_v4))]
    _reserved_52: [0; 8],
    hidden_flags: 0,
    #[cfg(chaos_p67_v4)]
    _reserved_77: [0; 7],
    #[cfg(not(chaos_p67_v4))]
    _reserved_61: [0; 3],
};

const PAGE_TEMPLATE: FirmwarePageDescriptor = FirmwarePageDescriptor {
    parent_descriptor: core::ptr::null(),
    _reserved_04: [0; 12],
    page_name: PAGE_NAME.as_ptr(),
    page_id: CHAOS_PAGE_ID,
    app_id: 0,
    flags: 0,
    _reserved_26: [0; 2],
    scheduler_deadline: i32::MAX,
    #[cfg(not(chaos_lvgl8))]
    scheduler_priority: i32::MAX,
    #[cfg(chaos_p67_v4)]
    _reserved_36: 0,
    async_destroy_state: 0,
    #[cfg(chaos_p67_v4)]
    page_options: 0,
    lifecycle_state: 0,
    layer: 0,
    page_kind: 0,
    #[cfg(not(chaos_p67_v4))]
    _reserved_43: 0,
    #[cfg(chaos_p67_v4)]
    _reserved_48: 0,
    activity_context: core::ptr::null(),
    root_object: core::ptr::null_mut(),
    on_signal: core::ptr::null(),
    runtime_default_56: core::ptr::null(),
    _reserved_60: [0; 4],
    registry_prev: core::ptr::null(),
    registry_next: core::ptr::null(),
    runtime_parent: core::ptr::null(),
    on_create: Some(chaos_on_create),
    #[cfg(chaos_p67_v4)]
    after_create: None,
    #[cfg(chaos_manual_entry)]
    on_resume: None,
    #[cfg(not(chaos_manual_entry))]
    on_resume: Some(chaos_on_resume),
    on_foreground_data: core::ptr::null(),
    on_start: None,
    #[cfg(chaos_manual_entry)]
    on_pause: None,
    #[cfg(not(chaos_manual_entry))]
    on_pause: Some(chaos_on_pause),
    #[cfg(chaos_manual_entry)]
    on_stop: None,
    #[cfg(not(chaos_manual_entry))]
    on_stop: Some(chaos_on_pause),
    #[cfg(chaos_manual_entry)]
    on_ui_destroy: None,
    #[cfg(not(chaos_manual_entry))]
    on_ui_destroy: Some(chaos_on_ui_destroy),
    extension_104: core::ptr::null(),
    extension_108: core::ptr::null(),
    #[cfg(not(chaos_p67_v4))]
    _reserved_112: [0; 4],
    #[cfg(chaos_p67_v4)]
    runtime_tail: [0; 44],
};

static mut PAGE_DESC: FirmwarePageDescriptor = PAGE_TEMPLATE;
#[cfg(not(chaos_manual_entry))]
static mut SETTINGS_DESC: FirmwarePageDescriptor = FirmwarePageDescriptor {
    page_name:b"chaos_settings\0".as_ptr(), page_id:crate::core_pages::SETTINGS_ID,
    on_create:Some(crate::core_pages::on_create),on_resume:Some(crate::core_pages::on_resume),
    on_pause:Some(crate::core_pages::on_pause),on_stop:Some(crate::core_pages::on_pause),
    on_ui_destroy:Some(crate::core_pages::on_destroy),..PAGE_TEMPLATE
};
#[cfg(not(chaos_manual_entry))]
static mut ABOUT_DESC: FirmwarePageDescriptor = FirmwarePageDescriptor {
    page_name:b"chaos_about\0".as_ptr(), page_id:crate::core_pages::ABOUT_ID,
    on_create:Some(crate::core_pages::on_create),on_resume:Some(crate::core_pages::on_resume),
    on_pause:Some(crate::core_pages::on_pause),on_stop:Some(crate::core_pages::on_pause),
    on_ui_destroy:Some(crate::core_pages::on_destroy),..PAGE_TEMPLATE
};
#[cfg(not(chaos_manual_entry))]
static mut TOOLS_DESC: FirmwarePageDescriptor = FirmwarePageDescriptor {
    page_name:b"chaos_tools\0".as_ptr(), page_id:crate::core_pages::TOOLS_ID,
    on_create:Some(crate::core_pages::on_create),on_resume:Some(crate::core_pages::on_resume),
    on_pause:Some(crate::core_pages::on_pause),on_stop:Some(crate::core_pages::on_pause),
    on_ui_destroy:Some(crate::core_pages::on_destroy),..PAGE_TEMPLATE
};
#[cfg(feature = "cube-intake")]
static mut CUBE_MANAGEMENT_DESC: FirmwarePageDescriptor = FirmwarePageDescriptor {
    page_name: b"chaos_cube_management\0".as_ptr(),
    page_id: crate::cube_management::PAGE_ID,
    on_create: Some(crate::cube_management::on_create),
    on_resume: Some(crate::cube_management::on_resume),
    on_pause: Some(crate::cube_management::on_pause),
    on_stop: Some(crate::cube_management::on_pause),
    on_ui_destroy: Some(crate::cube_management::on_destroy),
    ..PAGE_TEMPLATE
};
#[cfg(feature = "cube-intake")]
static mut MOTION_GALLERY_DESC: FirmwarePageDescriptor = FirmwarePageDescriptor {
    page_name: b"chaos_motion_gallery\0".as_ptr(),
    page_id: crate::motion_gallery::PAGE_ID,
    on_create: Some(crate::motion_gallery::on_create),
    on_resume: Some(crate::motion_gallery::on_resume),
    on_pause: Some(crate::motion_gallery::on_pause),
    on_stop: Some(crate::motion_gallery::on_pause),
    on_ui_destroy: Some(crate::motion_gallery::on_destroy),
    ..PAGE_TEMPLATE
};
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
const CONNECT_TEMPLATE: FirmwarePageDescriptor = FirmwarePageDescriptor {
    on_create: Some(crate::connect_ui::on_create),
    on_resume: Some(crate::connect_ui::on_resume),
    on_pause: Some(crate::connect_ui::on_pause),
    on_stop: Some(crate::connect_ui::on_pause),
    on_ui_destroy: Some(crate::connect_ui::on_destroy),
    ..PAGE_TEMPLATE
};
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
static mut CONNECT_DESC: FirmwarePageDescriptor = FirmwarePageDescriptor {
    page_name: b"chaos_connect\0".as_ptr(),
    page_id: crate::connect_ui::CONNECT_ID,
    ..CONNECT_TEMPLATE
};
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
static mut CONNECT_APPROVAL_DESC: FirmwarePageDescriptor = FirmwarePageDescriptor {
    page_name: b"chaos_connect_approval\0".as_ptr(),
    page_id: crate::connect_ui::APPROVAL_ID,
    ..CONNECT_TEMPLATE
};

#[cfg(all(feature = "cube-intake", chaos_target_generated))]
const fn support_page(name: &'static [u8], id: u16) -> FirmwarePageDescriptor {
    FirmwarePageDescriptor {
        page_name: name.as_ptr(), page_id: id,
        on_create: Some(crate::core_pages::on_create), on_resume: Some(crate::core_pages::on_resume),
        on_pause: Some(crate::core_pages::on_pause), on_stop: Some(crate::core_pages::on_pause),
        on_ui_destroy: Some(crate::core_pages::on_destroy), ..PAGE_TEMPLATE
    }
}
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
static mut AGREEMENT_DESC: FirmwarePageDescriptor = support_page(b"chaos_agreement\0", crate::core_pages::AGREEMENT_ID);
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
static mut GROUPS_DESC: FirmwarePageDescriptor = support_page(b"chaos_groups\0", crate::core_pages::GROUPS_ID);
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
static mut PURCHASE_DESC: FirmwarePageDescriptor = support_page(b"chaos_purchase\0", crate::core_pages::PURCHASE_ID);

#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub(crate) fn internal_page(id: u16) -> Option<*mut FirmwarePageDescriptor> {
    Some(match id {
        crate::core_pages::SETTINGS_ID => core::ptr::addr_of_mut!(SETTINGS_DESC),
        crate::core_pages::ABOUT_ID => core::ptr::addr_of_mut!(ABOUT_DESC),
        crate::core_pages::AGREEMENT_ID => core::ptr::addr_of_mut!(AGREEMENT_DESC),
        crate::core_pages::GROUPS_ID => core::ptr::addr_of_mut!(GROUPS_DESC),
        crate::core_pages::PURCHASE_ID if crate::cube_pages::extension::slot().is_some() => {
            core::ptr::addr_of_mut!(PURCHASE_DESC)
        }
        crate::core_pages::TOOLS_ID => core::ptr::addr_of_mut!(TOOLS_DESC),
        crate::cube_management::PAGE_ID => core::ptr::addr_of_mut!(CUBE_MANAGEMENT_DESC),
        crate::motion_gallery::PAGE_ID => core::ptr::addr_of_mut!(MOTION_GALLERY_DESC),
        crate::connect_ui::CONNECT_ID => core::ptr::addr_of_mut!(CONNECT_DESC),
        crate::connect_ui::APPROVAL_ID => core::ptr::addr_of_mut!(CONNECT_APPROVAL_DESC),
        _ => return None,
    })
}
#[cfg(feature="p2-probe")]
static mut PLUGINS_DESC:FirmwarePageDescriptor=FirmwarePageDescriptor {
    page_name:b"chaos_plugins\0".as_ptr(),page_id:crate::plugin_pages::PAGE_ID,
    on_create:Some(crate::plugin_pages::on_create),on_resume:Some(crate::plugin_pages::on_resume),
    on_pause:Some(crate::plugin_pages::on_pause),on_stop:Some(crate::plugin_pages::on_pause),
    on_ui_destroy:Some(crate::plugin_pages::on_destroy),..PAGE_TEMPLATE
};

/// The v4 installer copies the app but retains the original page pointers.
/// Verify ownership before the launcher or any background service sees it.
#[cfg(all(any(chaos_p67_v4, chaos_p65), chaos_target_generated))]
unsafe fn owns_pages(installed: *mut c_void, id: u16, pages: &[*const c_void]) -> bool {
    if !platform::live_record(installed as u32, core::mem::size_of::<LauncherAppDescriptor>() as u32) {
        return false;
    }
    let app = &*installed.cast::<LauncherAppDescriptor>();
    if app.app_id != id || app.package_name.is_null() || app.launcher_icon_resource.is_null()
        || app.hidden_flags & 1 != 0
        || app.launcher_metadata_callback != chaos_display_name as *const () as *const c_void
    {
        return false;
    }
    // The AP reads a u16 count, a dictionary pointer at +4, then a dense
    // array of retained pointers at +8. Page IDs themselves can have gaps.
    let table = app.page_registry.cast::<u32>();
    platform::live_record(table as u32, 8 + 4 * pages.len() as u32)
        && table.cast::<u16>().read_volatile() as usize == pages.len()
        && table.add(1).read_volatile() != 0
        && pages
            .iter()
            .enumerate()
            .all(|(i, &page)| table.add(2 + i).read_volatile() == page as u32)
}

// A settings row still needs a registered application and page zero. Only
// publication of the launcher icon is optional. Missing or invalid legacy
// preferences retain the default icon, including on first installation.
#[cfg(all(feature = "cube-intake", any(chaos_application_service, chaos_p65, chaos_n67)))]
static LAUNCHER_PUBLISHED: AtomicBool = AtomicBool::new(false);

unsafe fn launcher_enabled() -> bool {
    #[cfg(chaos_manual_entry)]
    return true;
    #[cfg(not(chaos_manual_entry))]
    {
        let mut value = [0u8; 2];
        let n = crate::io::chaos_fs_read(
            b"/data/chaos/launcher.cfg\0".as_ptr(), value.as_mut_ptr(), 2,
        );
        n != 1 || value[0] != 0
    }
}

#[cfg(all(chaos_target_generated, not(chaos_manual_entry)))]
#[path = "platform/registration_notice.rs"]
mod registration_notice;

pub fn register() -> i32 {
    if REGISTERED.load(Ordering::Acquire) {
        return 0;
    }
    unsafe {
        // Pick the first free slot. A non-null lookup means *someone else's*
        // record is there — never ours, because we only register once.
        let mut chosen: u16 = 0;
        for candidate in APP_ID_CANDIDATES {
            if platform::app_lookup(candidate as u32).is_null() {
                chosen = candidate;
                break;
            }
        }
        if chosen == 0 {
            // Every candidate is taken. Refusing is correct: overwriting another
            // app's id or reusing a dead record both end in a launcher row that
            // opens onto nothing.
            return -2;
        }
        if REGISTERED.swap(true, Ordering::SeqCst) {
            return 0;
        }
        CHOSEN_APP_ID.store(chosen, Ordering::Release);

        let app = &mut *core::ptr::addr_of_mut!(APP_DESC);
        #[cfg(all(chaos_p65, feature = "cube-intake"))]
        { app.launcher_icon_resource = crate::components::asset!("chaos_icon.bin").as_ptr(); }
        app.app_id = chosen;
        let page = &mut *core::ptr::addr_of_mut!(PAGE_DESC);
        page.app_id = chosen;
        page.page_id = CHAOS_PAGE_ID;
        #[cfg(not(chaos_manual_entry))]
        {
            (*core::ptr::addr_of_mut!(SETTINGS_DESC)).app_id = chosen;
            (*core::ptr::addr_of_mut!(ABOUT_DESC)).app_id = chosen;
            (*core::ptr::addr_of_mut!(TOOLS_DESC)).app_id = chosen;
        }
        #[cfg(feature = "cube-intake")]
        {
            (*core::ptr::addr_of_mut!(CUBE_MANAGEMENT_DESC)).app_id = chosen;
            (*core::ptr::addr_of_mut!(MOTION_GALLERY_DESC)).app_id = chosen;
        }
        #[cfg(all(feature = "cube-intake", chaos_target_generated))]
        {
            (*core::ptr::addr_of_mut!(CONNECT_DESC)).app_id = chosen;
            (*core::ptr::addr_of_mut!(CONNECT_APPROVAL_DESC)).app_id = chosen;
        }
        #[cfg(feature="p2-probe")]
        { (*core::ptr::addr_of_mut!(PLUGINS_DESC)).app_id=chosen; }

        let pages = [core::ptr::addr_of!(PAGE_DESC).cast::<c_void>(),
            #[cfg(not(chaos_manual_entry))]
            core::ptr::addr_of!(SETTINGS_DESC).cast::<c_void>(),
            #[cfg(not(chaos_manual_entry))]
            core::ptr::addr_of!(ABOUT_DESC).cast::<c_void>(),
            #[cfg(not(chaos_manual_entry))]
            core::ptr::addr_of!(TOOLS_DESC).cast::<c_void>(),
            #[cfg(feature="p2-probe")]
            core::ptr::addr_of!(PLUGINS_DESC).cast::<c_void>(),
            #[cfg(all(feature = "cube-intake", chaos_target_generated))]
            core::ptr::addr_of!(CONNECT_DESC).cast::<c_void>(),
            #[cfg(all(feature = "cube-intake", chaos_target_generated))]
            core::ptr::addr_of!(CONNECT_APPROVAL_DESC).cast::<c_void>(),
            #[cfg(feature = "cube-intake")]
            core::ptr::addr_of!(CUBE_MANAGEMENT_DESC).cast::<c_void>(),
            #[cfg(feature = "cube-intake")]
            core::ptr::addr_of!(MOTION_GALLERY_DESC).cast::<c_void>()];
        // This firmware's installer has no status return. R0 after the call
        // can be a logging result or the input pointer; neither is an errno.
        // The registry lookup below is the installation acknowledgement.
        platform::app_install(
            core::ptr::addr_of!(APP_DESC).cast::<c_void>(),
            pages.as_ptr(),
            pages.len() as u32,
        );
        // Registering writes the record; whether it *took* is a separate
        // question. The old supervisor verifies with app_lookup before touching
        // the launcher row, because calling app_launcher_add on a record that
        // is not there walks an empty pointer and takes the system down.
        let installed = platform::app_lookup(chosen as u32);
        let rejected = installed.is_null();
        #[cfg(all(any(chaos_p67_v4, chaos_p65), chaos_target_generated))]
        let rejected = rejected || !owns_pages(installed, chosen, &pages);
        #[cfg(chaos_manual_entry)]
        let rejected = rejected || !platform::owns_page(installed, pages[0]);
        if rejected {
            // Withdraw local state only. The registry may retain our descriptor.
            CHOSEN_APP_ID.store(0, Ordering::Release);
            REGISTERED.store(false, Ordering::SeqCst);
            return if installed.is_null() { -1 } else { -3 };
        }
        // `app_launcher_add` is what the old supervisor calls "init_buffer":
        // registering the record is not enough, the launcher row has to be
        // built from it or the app never appears in the app list.
        if launcher_enabled() {
            platform::app_launcher_add(chosen);
            #[cfg(all(feature = "cube-intake", any(chaos_application_service, chaos_p65, chaos_n67)))]
            LAUNCHER_PUBLISHED.store(true, Ordering::Release);
        }
        #[cfg(all(chaos_target_generated, not(chaos_manual_entry)))]
        registration_notice::schedule();
        0
    }
}

pub fn registered() -> bool {
    REGISTERED.load(Ordering::Acquire)
}

/// True when this registration also published the Chaos launcher row.
/// Keeping this separate from `registered` lets callers distinguish a valid
/// app record from an intentionally disabled launcher shortcut.
#[cfg(all(feature = "cube-intake", any(chaos_application_service, chaos_p65, chaos_n67)))]
pub fn launcher_published() -> bool {
    LAUNCHER_PUBLISHED.load(Ordering::Acquire)
}

#[cfg(not(all(feature = "cube-intake", any(chaos_application_service, chaos_p65, chaos_n67))))]
pub fn launcher_published() -> bool {
    false
}

/// Only our own installed launcher record may be changed. Suppression is
/// UI-thread local to this registration and can always be released without
/// an active provider. The loader's original settings switch is independent.
#[cfg(all(feature = "cube-intake", any(chaos_application_service, chaos_p65, chaos_n67)))]
pub(crate) unsafe fn suppress_entries(hide: bool) -> bool {
    static OWNED: AtomicBool = AtomicBool::new(false);
    let owned = OWNED.load(Ordering::Acquire);
    if !hide {
        crate::settings_entry::suppress(false);
        if !owned { return true; }
    } else if !platform::about::install_shortcut() {
        suppress_entries(false);
        return false;
    }
    // An alternate entry must never restore an icon the installer omitted.
    if !LAUNCHER_PUBLISHED.load(Ordering::Acquire) {
        crate::settings_entry::suppress(hide);
        return true;
    }
    let id = app_id();
    if !registered() || id == 0 { return false; }
    let node = platform::app_lookup(u32::from(id)).cast::<LauncherAppDescriptor>();
    if node.is_null() || (*node).app_id != id
        || (*node).launcher_metadata_callback != chaos_display_name as *const c_void
    {
        return false;
    }
    let flags = core::ptr::addr_of_mut!((*node).hidden_flags);
    let previous = flags.read_volatile();
    if hide && !owned && previous & 1 != 0 {
        return false;
    }
    if (previous & 1 != 0) != hide {
        flags.write_volatile((previous & !1) | u8::from(hide));
        let remove: unsafe extern "C" fn(u32) =
            core::mem::transmute(crate::generated_symbols::SYMBOLS.app_launcher_remove);
        remove(u32::from(id));
        if !hide { platform::app_launcher_add(id); }
    }
    OWNED.store(hide, Ordering::Release);
    if hide { crate::settings_entry::suppress(true); }
    true
}

pub fn page_is_live() -> bool {
    PAGE_LIVE.load(Ordering::Acquire)
}

pub unsafe fn page_descriptor() -> *mut c_void {
    core::ptr::addr_of_mut!(PAGE_DESC).cast::<c_void>()
}
