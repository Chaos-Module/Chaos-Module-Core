//! Run Cube lifecycle callbacks on the native UI owner.

use crate::{
    cube_abi::{calling_task, Resident},
    cube_intake::COUNT,
    cube_pages, cube_readouts, platform,
};
use chaos_sdk::cube::{RegisterHomeCards, RegisterResourceSampler};
use core::{
    cell::UnsafeCell,
    ffi::c_void,
    mem, ptr,
    sync::atomic::{AtomicU32, AtomicU8, AtomicUsize, Ordering},
};

#[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
mod local;
#[cfg(any(chaos_scoped_files, chaos_n67_scoped_files))]
mod scoped;
#[cfg(chaos_application_service)]
pub(crate) mod gnss;
#[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
pub(crate) use local::installation_tag;

const UI_POLL_MS: u32 = 150;
const IDLE: u8 = 0;
const QUEUED: u8 = 1;
const RUNNING: u8 = 2;
const FINISHED: u8 = 3;
const RELEASING: u8 = 4;
// An enable raced withdrawal. Keep its verified image and request intact
// until consent returns. No activation or signed-update trial runs meanwhile.
const HELD: u8 = 5;

#[repr(C)]
struct HostV1 {
    size: u32,
    abi: u32,
    owner: u32,
    open_page: extern "C" fn(u32, u32) -> i32,
    redraw: extern "C" fn(u32),
    register_resource_sampler: Option<RegisterResourceSampler>,
    register_home_cards: Option<RegisterHomeCards>,
    // Chaos tail after the resource sampler: system switches that a module
    // renders but Core owns. Callbacks report unavailable on targets without a
    // verified firmware path instead of borrowing another target's address.
    get_touch_palm: extern "C" fn(u32) -> i32,
    set_touch_palm: extern "C" fn(u32, u32) -> i32,
    get_brightness: extern "C" fn(u32) -> i32,
    set_brightness: extern "C" fn(u32, u32) -> i32,
    get_auto_brightness: extern "C" fn(u32) -> i32,
    set_auto_brightness: extern "C" fn(u32, u32) -> i32,
    get_screen_timeout_ms: extern "C" fn(u32) -> i32,
    register_input_provider: extern "C" fn(u32, u32) -> i32,
    request_input: unsafe extern "C" fn(u32, *const u8, u32) -> i32,
    read_input: unsafe extern "C" fn(u32, *mut u8, u32, *mut u32) -> i32,
    edit_input: unsafe extern "C" fn(u32, u32) -> i32,
    finish_input: unsafe extern "C" fn(u32, u32) -> i32,
    input_session: unsafe extern "C" fn(u32) -> u32,
    request_numeric: unsafe extern "C" fn(u32, *const u8, u32, u32) -> i32,
    input_kind: unsafe extern "C" fn(u32) -> u32,
    set_screen_timeout_ms: extern "C" fn(u32, u32) -> i32,
    get_datetime: unsafe extern "C" fn(u32, *mut platform::calendar::DateTime) -> i32,
    set_date: extern "C" fn(u32, u32, u32) -> i32,
    set_time: extern "C" fn(u32, u32, u32) -> i32,
    get_screen_flip: extern "C" fn(u32) -> i32,
    set_screen_flip: extern "C" fn(u32, u32) -> i32,
    read_config: unsafe extern "C" fn(u32, *mut u8, u32) -> i32,
    write_config: unsafe extern "C" fn(u32, *const u8, u32) -> i32,
    set_system_about: unsafe extern "C" fn(u32, u32, *const u8, u32) -> i32,
    request_text: unsafe extern "C" fn(u32, *const u8, u32, u32) -> i32,
    terminal_start: extern "C" fn(u32) -> i32,
    terminal_write: unsafe extern "C" fn(u32, *const u8, u32) -> i32,
    terminal_read: unsafe extern "C" fn(u32, *mut u8, u32) -> i32,
    terminal_close: extern "C" fn(u32) -> i32,
    request_styled_input: unsafe extern "C" fn(u32, *const u8, u32, u32, u32) -> i32,
    idle_backoff: extern "C" fn(u32, u32) -> i32,
    local_name: Option<unsafe extern "C" fn(u32, *mut u8, u32) -> i32>,
    rename_local: Option<unsafe extern "C" fn(u32, *const u8, u32) -> i32>,
    motion: extern "C" fn(u32, Option<crate::cube_development::MotionHandler>) -> i32,
    overlay: extern "C" fn(u32, u32, u32, Option<unsafe extern "C" fn(u32)>) -> i32,
    shortcut: extern "C" fn(u32, u32) -> i32,
    media: extern "C" fn(u32, u32, u32, u32) -> i32,
    media_state: extern "C" fn(u32) -> i32,
    transitions: extern "C" fn(u32, Option<crate::cube_development::TransitionHandler>) -> i32,
    #[cfg(any(chaos_surface_services, chaos_p65))]
    launcher: extern "C" fn(u32, i32) -> i32,
    #[cfg(any(chaos_surface_services, chaos_p65))]
    register_encoder: extern "C" fn(u32, Option<crate::cube_development::capture::Encoder>) -> i32,
    #[cfg(any(chaos_surface_services, chaos_p65))]
    slots: extern "C" fn(u32, u32, u32, u32) -> i32,
    #[cfg(any(chaos_surface_services, chaos_p65))]
    background: extern "C" fn(u32, Option<crate::cube_development::background::Filter>, u32) -> i32,
    #[cfg(any(chaos_surface_services, chaos_p65))]
    read_legacy: unsafe extern "C" fn(u32, *mut u8, u32) -> i32,
    #[cfg(any(chaos_surface_services, chaos_p65))]
    dock: extern "C" fn(u32, u32, Option<crate::cube_development::dot::Dock>) -> i32,
    #[cfg(chaos_n67)]
    _n67_before_grid: [usize; 6],
    #[cfg(any(chaos_surface_services, chaos_p65, chaos_n67))]
    grid:
        unsafe extern "C" fn(u32, *const f32, Option<platform::watch_display::grid::Model>) -> i32,
    #[cfg(any(chaos_surface_services, chaos_p65))]
    legacy_slot: unsafe extern "C" fn(u32, u32, *mut u8, u32) -> i32,
    #[cfg(any(chaos_surface_services, chaos_p65))]
    scene: crate::cube_development::background::Configure,
    #[cfg(any(chaos_surface_services, chaos_p65))]
    fan: extern "C" fn(u32, Option<crate::cube_development::dot::Fan>) -> i32,
    #[cfg(any(chaos_surface_services, chaos_p65))]
    media_defaults: extern "C" fn(u32, u32) -> i32,
    #[cfg(chaos_n67)]
    _n67_before_scene: [usize; 4],
    #[cfg(any(chaos_surface_services, chaos_p65, chaos_n67))]
    scene_split: crate::cube_development::background::SplitConfigure,
    #[cfg(any(chaos_surface_services, chaos_p65, chaos_n67))]
    theme:
        unsafe extern "C" fn(u32, u32, u32, u32, *mut platform::watch_display::theme::List) -> i32,
    #[cfg(any(chaos_surface_services, chaos_p65, chaos_n67))]
    health: unsafe extern "C" fn(u32, u32, u32, u32, u32, u32) -> i32,
    #[cfg(any(chaos_surface_services, chaos_p65, chaos_n67))]
    health_record: unsafe extern "C" fn(u32, u32, *mut platform::p67_health::Edit, u32) -> i32,
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    applications: unsafe extern "C" fn(u32, u32, *mut platform::p67_apps::Catalog, u32) -> i32,
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    local: unsafe extern "C" fn(u32, u32, *mut u8, u32) -> i32,
    // 053 has the scoped-file host without the application/log services.
    // Keep the published host-tail offsets so the scoped_files ABI stays at
    // 256; these reserved slots are never called and remain zero.
    #[cfg(all(chaos_scoped_files, not(any(chaos_application_service, chaos_p65, chaos_n67))))]
    _reserved_applications: usize,
    #[cfg(all(chaos_scoped_files, not(any(chaos_application_service, chaos_p65, chaos_n67))))]
    _reserved_local: usize,
    #[cfg(chaos_log_mask)]
    log_mask: unsafe extern "C" fn(u32, i32) -> i32,
    #[cfg(all(chaos_scoped_files, not(chaos_log_mask)))]
    _reserved_log_mask: usize,
    #[cfg(chaos_scoped_files)]
    scoped_files: unsafe extern "C" fn(u32, u32, *mut scoped::Request) -> i32,
    #[cfg(chaos_application_service)]
    _reserved_grid_planes: usize,
    #[cfg(chaos_application_service)]
    frame_meter: extern "C" fn(u32, Option<crate::fps::Sample>) -> i32,
    #[cfg(chaos_application_service)]
    gnss_tag: u32,
    #[cfg(chaos_application_service)]
    gnss_time: unsafe extern "C" fn(u32, u32, *mut gnss::View, u32) -> i32,
    #[cfg(chaos_p65)]
    grid_planes: unsafe extern "C" fn(u32, u32, u32, *const f32) -> i32,
    // N67 exposes the verified syslog mask at 252 and scoped files at 256.
    #[cfg(all(chaos_n67_scoped_files, not(chaos_scoped_files)))]
    log_mask: unsafe extern "C" fn(u32, i32) -> i32,
    #[cfg(all(chaos_n67_scoped_files, not(chaos_scoped_files)))]
    scoped_files: unsafe extern "C" fn(u32, u32, *mut scoped::Request) -> i32,
}

#[cfg(feature = "signed-updates")]
pub(crate) const HOST_SIZE: usize = mem::size_of::<HostV1>();

#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(mem::offset_of!(HostV1, register_resource_sampler) == 20);
    assert!(mem::offset_of!(HostV1, register_home_cards) == 24);
    assert!(mem::offset_of!(HostV1, get_touch_palm) == 28);
    assert!(mem::offset_of!(HostV1, get_brightness) == 36);
    assert!(mem::offset_of!(HostV1, get_screen_timeout_ms) == 52);
    assert!(mem::offset_of!(HostV1, request_numeric) == 80);
    assert!(mem::offset_of!(HostV1, request_styled_input) == 144);
    assert!(mem::offset_of!(HostV1, local_name) == 152);
    #[cfg(any(chaos_surface_services, chaos_p65, chaos_n67))]
    assert!(mem::offset_of!(HostV1, health) == 236);
    #[cfg(any(chaos_surface_services, chaos_p65, chaos_n67))]
    assert!(mem::offset_of!(HostV1, health_record) == 240);
    #[cfg(all(
        chaos_surface_services,
        not(chaos_application_service),
        not(chaos_scoped_files)
    ))]
    assert!(mem::size_of::<HostV1>() == 244);
    #[cfg(all(
        chaos_surface_services,
        chaos_scoped_files,
        not(chaos_application_service)
    ))]
    assert!(mem::offset_of!(HostV1, scoped_files) == 256 && mem::size_of::<HostV1>() == 260);
    #[cfg(chaos_application_service)]
    assert!(
        mem::offset_of!(HostV1, applications) == 244
            && mem::offset_of!(HostV1, local) == 248
            && mem::offset_of!(HostV1, log_mask) == 252
            && mem::offset_of!(HostV1, scoped_files) == 256
            && mem::offset_of!(HostV1, frame_meter) == 264
            && mem::offset_of!(HostV1, gnss_tag) == 268
            && mem::offset_of!(HostV1, gnss_time) == 272
            && mem::size_of::<HostV1>() == 276
    );
    #[cfg(chaos_n67)]
    assert!(mem::offset_of!(HostV1, grid)==208 && mem::offset_of!(HostV1, scene_split)==228 && mem::offset_of!(HostV1, theme)==232);
    #[cfg(chaos_p65)]
    assert!(
        mem::offset_of!(HostV1, launcher) == 184
            && mem::offset_of!(HostV1, register_encoder) == 188
            && mem::offset_of!(HostV1, slots) == 192
            && mem::offset_of!(HostV1, background) == 196
            && mem::offset_of!(HostV1, dock) == 204
            && mem::offset_of!(HostV1, grid) == 208
            && mem::offset_of!(HostV1, scene) == 216
            && mem::offset_of!(HostV1, fan) == 220
            && mem::offset_of!(HostV1, media_defaults) == 224
            && mem::offset_of!(HostV1, scene_split) == 228
            && mem::offset_of!(HostV1, theme) == 232
            && mem::offset_of!(HostV1, applications) == 244
            && mem::offset_of!(HostV1, local) == 248
            && mem::offset_of!(HostV1, log_mask) == 252
            && mem::offset_of!(HostV1, scoped_files) == 256
            && mem::offset_of!(HostV1, grid_planes) == 260
            && mem::size_of::<HostV1>() == 264
    );
    #[cfg(not(any(chaos_surface_services, chaos_p65, chaos_n67_scoped_files)))]
    assert!(mem::size_of::<HostV1>() == 184);
    #[cfg(all(chaos_n67_scoped_files, not(chaos_scoped_files)))]
    assert!(
        mem::offset_of!(HostV1, applications) == 244
            && mem::offset_of!(HostV1, local) == 248
            && mem::offset_of!(HostV1, log_mask) == 252
            && mem::offset_of!(HostV1, scoped_files) == 256
            && mem::size_of::<HostV1>() == 260
    );
};

impl HostV1 {
    const fn new(owner: u32, resource_sampler: bool) -> Self {
        Self {
            size: mem::size_of::<Self>() as u32,
            abi: 1,
            owner,
            open_page,
            redraw,
            register_resource_sampler: if resource_sampler {
                Some(cube_readouts::register)
            } else {
                None
            },
            register_home_cards: if resource_sampler {
                Some(cube_readouts::register_cards)
            } else {
                None
            },
            get_touch_palm,
            set_touch_palm,
            get_brightness,
            set_brightness,
            get_auto_brightness,
            set_auto_brightness,
            get_screen_timeout_ms,
            register_input_provider: crate::cube_input::register,
            request_input: crate::cube_input::request,
            read_input: crate::cube_input::read,
            edit_input: crate::cube_input::edit,
            finish_input: crate::cube_input::finish,
            input_session: crate::cube_input::generation,
            request_numeric: crate::cube_input::request_numeric,
            input_kind: crate::cube_input::kind,
            set_screen_timeout_ms,
            get_datetime,
            set_date,
            set_time,
            get_screen_flip,
            set_screen_flip,
            read_config,
            write_config,
            set_system_about,
            request_text: crate::cube_input::request_text,
            terminal_start,
            terminal_write,
            terminal_read,
            terminal_close,
            request_styled_input: crate::cube_input::request_styled_input,
            idle_backoff,
            #[cfg(all(not(chaos_lvgl8), chaos_target_generated))]
            local_name: Some(local_name),
            #[cfg(all(not(chaos_lvgl8), chaos_target_generated))]
            rename_local: Some(rename_local),
            #[cfg(all(chaos_n67_scoped_files, not(chaos_scoped_files)))]
            local_name: Some(n67_local_name),
            #[cfg(all(chaos_n67_scoped_files, not(chaos_scoped_files)))]
            rename_local: Some(n67_rename_local),
            #[cfg(all(
                any(chaos_lvgl8, not(chaos_target_generated)),
                not(chaos_n67_scoped_files)
            ))]
            local_name: None,
            #[cfg(all(
                any(chaos_lvgl8, not(chaos_target_generated)),
                not(chaos_n67_scoped_files)
            ))]
            rename_local: None,
            motion: crate::cube_development::motion,
            overlay: crate::cube_development::overlay,
            shortcut: crate::cube_development::shortcut,
            media: crate::cube_development::media,
            media_state: crate::cube_development::media_state,
            transitions: crate::cube_development::transitions,
            #[cfg(any(chaos_surface_services, chaos_p65))]
            launcher: crate::platform::watch_display::launcher,
            #[cfg(any(chaos_surface_services, chaos_p65))]
            register_encoder: crate::cube_development::capture::register,
            #[cfg(any(chaos_surface_services, chaos_p65))]
            slots: crate::cube_development::dot::slots,
            #[cfg(any(chaos_surface_services, chaos_p65))]
            background: crate::cube_development::background::register,
            #[cfg(any(chaos_surface_services, chaos_p65))]
            read_legacy,
            #[cfg(any(chaos_surface_services, chaos_p65))]
            dock: crate::cube_development::dot::dock,
            #[cfg(chaos_n67)]
            _n67_before_grid: [0; 6],
            #[cfg(any(chaos_surface_services, chaos_p65, chaos_n67))]
            grid: platform::watch_display::grid::register,
            #[cfg(any(chaos_surface_services, chaos_p65))]
            legacy_slot,
            #[cfg(any(chaos_surface_services, chaos_p65))]
            scene: crate::cube_development::background::configure,
            #[cfg(any(chaos_surface_services, chaos_p65))]
            fan: crate::cube_development::dot::fan,
            #[cfg(any(chaos_surface_services, chaos_p65))]
            media_defaults: crate::cube_development::capture::defaults,
            #[cfg(chaos_n67)]
            _n67_before_scene: [0; 4],
            #[cfg(any(chaos_surface_services, chaos_p65, chaos_n67))]
            scene_split: crate::cube_development::background::configure_split,
            #[cfg(any(chaos_surface_services, chaos_p65, chaos_n67))]
            theme: platform::watch_display::theme::command,
            #[cfg(any(chaos_surface_services, chaos_p65, chaos_n67))]
            health: platform::p67_health::command,
            #[cfg(any(chaos_surface_services, chaos_p65, chaos_n67))]
            health_record: platform::p67_health::record,
            #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
            applications: platform::p67_apps::command,
            #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
            local: local::command,
            #[cfg(all(chaos_scoped_files, not(any(chaos_application_service, chaos_p65, chaos_n67))))]
            _reserved_applications: 0,
            #[cfg(all(chaos_scoped_files, not(any(chaos_application_service, chaos_p65, chaos_n67))))]
            _reserved_local: 0,
            #[cfg(chaos_log_mask)]
            log_mask,
            #[cfg(all(chaos_scoped_files, not(chaos_log_mask)))]
            _reserved_log_mask: 0,
            #[cfg(chaos_scoped_files)]
            scoped_files: scoped::call,
            #[cfg(chaos_application_service)]
            _reserved_grid_planes: 0,
            #[cfg(chaos_application_service)]
            frame_meter: crate::fps::configure,
            #[cfg(chaos_application_service)]
            gnss_tag: 0x32544e47,
            #[cfg(chaos_application_service)]
            gnss_time: gnss::call,
            #[cfg(chaos_p65)]
            grid_planes: platform::watch_display::grid::planes,
            #[cfg(all(chaos_n67_scoped_files, not(chaos_scoped_files)))]
            log_mask: n67_log_mask,
            #[cfg(all(chaos_n67_scoped_files, not(chaos_scoped_files)))]
            scoped_files: scoped::call,
        }
    }
}

extern "C" fn get_touch_palm(_owner: u32) -> i32 {
    if !is_ui_owner() {
        return -13;
    }
    crate::touch_palm::get()
}

extern "C" fn set_touch_palm(_owner: u32, value: u32) -> i32 {
    if !is_ui_owner() {
        return -13;
    }
    crate::touch_palm::set(value)
}

extern "C" fn get_brightness(_owner: u32) -> i32 {
    if !is_ui_owner() {
        return -13;
    }
    crate::brightness::get()
}

extern "C" fn get_auto_brightness(_owner: u32) -> i32 {
    if !is_ui_owner() {
        return -13;
    }
    crate::brightness::get_auto()
}

extern "C" fn set_brightness(owner: u32, nit: u32) -> i32 {
    if !is_ui_owner() || !unsafe { cube_pages::event_owner(owner) } {
        return -13;
    }
    crate::brightness::set(nit)
}

extern "C" fn set_auto_brightness(owner: u32, enabled: u32) -> i32 {
    if !is_ui_owner() || !unsafe { cube_pages::event_owner(owner) } {
        return -13;
    }
    crate::brightness::set_auto(enabled)
}

extern "C" fn get_screen_timeout_ms(_owner: u32) -> i32 {
    if !is_ui_owner() {
        return -13;
    }
    crate::screen_timeout::get_ms()
}
extern "C" fn set_screen_timeout_ms(owner: u32, milliseconds: u32) -> i32 {
    if !is_ui_owner() || !unsafe { cube_pages::event_owner(owner) } {
        return -13;
    }
    crate::screen_timeout::set_ms(milliseconds)
}

unsafe extern "C" fn get_datetime(owner: u32, out: *mut platform::calendar::DateTime) -> i32 {
    if !is_ui_owner() || !cube_pages::callback_owner(owner) {
        return -13;
    }
    if out.is_null() || !out.is_aligned() {
        return -22;
    }
    match platform::calendar::now() {
        Some(value) => {
            out.write(value);
            0
        }
        None => -5,
    }
}
extern "C" fn set_date(owner: u32, month: u32, day: u32) -> i32 {
    if !is_ui_owner() || !unsafe { cube_pages::event_owner(owner) } {
        return -13;
    }
    platform::calendar::set_date(month, day)
}
extern "C" fn set_time(owner: u32, hour: u32, minute: u32) -> i32 {
    if !is_ui_owner() || !unsafe { cube_pages::event_owner(owner) } {
        return -13;
    }
    platform::calendar::set_time(hour, minute)
}

extern "C" fn terminal_start(owner: u32) -> i32 {
    if !is_ui_owner() || !unsafe { cube_pages::event_owner(owner) } {
        return -13;
    }
    crate::terminal::start(owner)
}
unsafe extern "C" fn terminal_write(owner: u32, bytes: *const u8, length: u32) -> i32 {
    if !is_ui_owner() || !cube_pages::event_owner(owner) {
        return -13;
    }
    if bytes.is_null() || length == 0 || length > 512 {
        return -22;
    }
    crate::terminal::write(owner, core::slice::from_raw_parts(bytes, length as usize))
}
unsafe extern "C" fn terminal_read(owner: u32, out: *mut u8, capacity: u32) -> i32 {
    if !is_ui_owner() || !cube_pages::callback_owner(owner) {
        return -13;
    }
    if out.is_null() || capacity == 0 || capacity > 1024 {
        return -22;
    }
    crate::terminal::read(
        owner,
        core::slice::from_raw_parts_mut(out, capacity as usize),
    )
}
extern "C" fn terminal_close(owner: u32) -> i32 {
    if owner_index(owner).is_none() {
        return -13;
    }
    crate::terminal::close(owner)
}

static mut STARTING: Option<(usize, u32)> = None;
static mut ACTIVATING_IMAGE: Option<Resident> = None;
static mut STOPPING: u32 = 0;

pub(crate) unsafe fn service_owner(owner: u32) -> bool {
    owner != 0
        && is_ui_owner()
        && (cube_pages::callback_owner(owner)
            || STOPPING == owner
            || STARTING.is_some_and(|(_, id)| id == owner))
}
pub(crate) unsafe fn valid_handler(owner: u32, address: usize) -> bool {
    if !service_owner(owner) {
        return false;
    }
    if STARTING.is_some_and(|(_, id)| id == owner) {
        return ACTIVATING_IMAGE.is_some_and(|image| image.contains_callback(address));
    }
    owner_index(owner)
        .and_then(|index| active(index))
        .is_some_and(|(image, _)| image.contains_callback(address))
}
#[cfg(chaos_target_generated)]
pub(crate) unsafe fn starting(owner: u32) -> bool {
    STARTING.is_some_and(|(_, id)| id == owner)
}
#[cfg(chaos_target_generated)]
pub(crate) unsafe fn stopping(owner: u32) -> bool {
    STOPPING == owner
}
pub(crate) fn owner_index(owner: u32) -> Option<usize> {
    if !is_ui_owner() {
        return None;
    }
    unsafe {
        if let Some((index, id)) = STARTING {
            if owner == id {
                return Some(index);
            }
        }
        (0..COUNT).find(|&i| active(i).is_some_and(|(_, id)| id == owner))
    }
}

/// A Cube service may be registered while its module is being activated, before
/// a page render or event callback exists.  Deactivation has the same shape
/// because the manager calls it after the page has been released.  Keep this
/// check tied to the Core-owned lifecycle table so those two transitions can
/// still authenticate their owner without opening a general cross-module path.
pub(crate) unsafe fn live_owner(owner: u32) -> bool {
    if owner == 0 || !is_ui_owner() {
        return false;
    }
    if STARTING.is_some_and(|(_, id)| id == owner) {
        return true;
    }
    (0..COUNT).any(|index| active(index).is_some_and(|(_, id)| id == owner))
}
unsafe fn config_path(owner: u32, suffix: &[u8]) -> Option<[u8; 160]> {
    let directory = crate::cube_intake::configuration_directory(owner_index(owner)?)?;
    let length = directory.len().checked_sub(1)?;
    if length + suffix.len() + 1 > 160 {
        return None;
    }
    let mut path = [0; 160];
    path[..length].copy_from_slice(&directory[..length]);
    path[length..length + suffix.len()].copy_from_slice(suffix);
    Some(path)
}
unsafe extern "C" fn read_config(owner: u32, out: *mut u8, capacity: u32) -> i32 {
    let Some(path) = config_path(owner, b"/config.bin") else {
        return -13;
    };
    read_setting(&path, out, capacity)
}
#[cfg(any(chaos_surface_services, chaos_p65))]
unsafe extern "C" fn read_legacy(owner: u32, out: *mut u8, capacity: u32) -> i32 {
    let Some((index, id)) = STARTING else {
        return -13;
    };
    if !is_ui_owner() || id != owner {
        return -13;
    }
    let Some(path) = crate::cube_intake::legacy_setting(index, 0) else {
        return -2;
    };
    if let Some(local) = config_path(owner, b"/config.bin") {
        let mut existing = [0u8; 1];
        if read_setting(&local, existing.as_mut_ptr(), 1) != -2 {
            return -13;
        }
    } else {
        return -13;
    }
    read_setting(path, out, capacity)
}
#[cfg(any(chaos_surface_services, chaos_p65))]
unsafe extern "C" fn legacy_slot(owner: u32, slot: u32, out: *mut u8, capacity: u32) -> i32 {
    if slot == 0 {
        return read_legacy(owner, out, capacity);
    }
    let Some((index, id)) = STARTING else {
        return -13;
    };
    if !is_ui_owner() || id != owner {
        return -13;
    }
    let Some(path) = crate::cube_intake::legacy_setting(index, slot) else {
        return -2;
    };
    read_setting(path, out, capacity)
}
unsafe fn read_setting(path: &[u8], out: *mut u8, capacity: u32) -> i32 {
    if out.is_null() || capacity == 0 || capacity > 512 {
        return -22;
    }
    let fd = platform::fs_open(
        path.as_ptr(),
        platform::O_RDONLY | crate::generated_symbols::FS_O_NOFOLLOW,
        0,
    );
    if fd < 0 {
        return if platform::native_modules::missing_file(fd) {
            -2
        } else {
            -5
        };
    }
    let mut bytes = [0; 513];
    let mut count = 0;
    while count < bytes.len() {
        let got = platform::fs_read(
            fd,
            bytes.as_mut_ptr().add(count).cast(),
            (bytes.len() - count) as u32,
        );
        if got < 0 || got as usize > bytes.len() - count {
            platform::fs_close(fd);
            return -5;
        }
        if got == 0 {
            break;
        }
        count += got as usize;
    }
    if platform::fs_close(fd) != 0 {
        return -5;
    }
    if count as u32 > capacity {
        return -28;
    }
    ptr::copy_nonoverlapping(bytes.as_ptr(), out, count);
    count as i32
}
unsafe extern "C" fn write_config(owner: u32, bytes: *const u8, length: u32) -> i32 {
    if !is_ui_owner() {
        return -13;
    }
    let allowed = cube_pages::event_owner(owner);
    #[cfg(any(chaos_surface_services, chaos_p65))]
    let allowed = allowed || crate::cube_development::dot::saving(owner);
    if !allowed {
        return -13;
    }
    if bytes.is_null() || length == 0 || length > 512 {
        return -22;
    }
    let Some(path) = config_path(owner, b"/config.bin") else {
        return -13;
    };
    let stage = config_path(owner, b"/config.new").unwrap();
    if !crate::cube_intake::prepare_configuration_directory(owner_index(owner).unwrap()) {
        return -5;
    }
    let flags = platform::O_WRONLY
        | platform::O_CREAT
        | platform::O_TRUNC
        | crate::generated_symbols::FS_O_NOFOLLOW;
    let fd = platform::fs_open(stage.as_ptr(), flags, 0o600);
    if fd < 0 {
        return -5;
    }
    let wrote = crate::io::fs_write_all(fd, core::slice::from_raw_parts(bytes, length as usize));
    let closed = platform::fs_close(fd) == 0;
    if !wrote || !closed || !platform::native_modules::rename_path(&stage, &path) {
        return -5;
    }
    0
}
#[cfg(chaos_log_mask)]
unsafe extern "C" fn log_mask(owner: u32, value: i32) -> i32 {
    let Some(index) = owner_index(owner) else {
        return -13;
    };
    if crate::cube_intake::service_role(index) != 7 {
        return -13;
    }
    if value != -1 {
        let Ok(mask) = u8::try_from(value) else {
            return -22;
        };
        if !STARTING.is_some_and(|(_, id)| id == owner) && !cube_pages::event_owner(owner) {
            return -13;
        }
        platform::log_mask::apply(mask);
    }
    i32::from(platform::log_mask::current())
}

#[cfg(all(chaos_n67_scoped_files, not(chaos_scoped_files)))]
unsafe extern "C" fn n67_log_mask(owner: u32, value: i32) -> i32 {
    let Some(index) = owner_index(owner) else {
        return -13;
    };
    if crate::cube_intake::service_role(index) != 7 {
        return -13;
    }
    if value != -1 {
        let Ok(mask) = u8::try_from(value) else {
            return -22;
        };
        if !STARTING.is_some_and(|(_, id)| id == owner) && !cube_pages::event_owner(owner) {
            return -13;
        }
        platform::log_mask::apply(mask);
    }
    i32::from(platform::log_mask::current())
}

unsafe extern "C" fn set_system_about(owner: u32, field: u32, text: *const u8, length: u32) -> i32 {
    if owner_index(owner).is_none()
        || !STARTING.is_some_and(|(_, id)| id == owner) && !cube_pages::event_owner(owner)
    {
        return -13;
    }
    if length > 63 || length != 0 && text.is_null() {
        return -22;
    }
    let bytes = if length == 0 {
        &[]
    } else {
        core::slice::from_raw_parts(text, length as usize)
    };
    platform::about::set(owner, field, bytes)
}

static mut ROTATION_OWNER: Option<(u32, u32)> = None;
pub(crate) extern "C" fn get_screen_flip(owner: u32) -> i32 {
    if !is_ui_owner() || !unsafe { cube_pages::callback_owner(owner) } {
        return -13;
    }
    unsafe { platform::rotation::get() }
}
pub(crate) extern "C" fn set_screen_flip(owner: u32, enabled: u32) -> i32 {
    if !is_ui_owner() || !unsafe { cube_pages::event_owner(owner) } {
        return -13;
    }
    apply_screen_flip(owner, enabled)
}
pub(crate) fn apply_screen_flip(owner: u32, enabled: u32) -> i32 {
    unsafe {
        if ROTATION_OWNER.is_some_and(|(other, _)| other != owner) {
            return -16;
        }
        let original = platform::rotation::get();
        if original < 0 {
            return original;
        }
        let status = platform::rotation::set(enabled);
        if status == 0 && matches!(ROTATION_OWNER, None) {
            ROTATION_OWNER = Some((owner, original as u32));
        }
        status
    }
}
#[cfg(all(not(chaos_lvgl8), chaos_target_generated))]
unsafe extern "C" fn local_name(owner: u32, out: *mut u8, capacity: u32) -> i32 {
    if !is_ui_owner() || !cube_pages::callback_owner(owner) {
        return -13;
    }
    if out.is_null() || capacity < 64 {
        return -22;
    }
    crate::local_name::snapshot(owner, out)
}

#[cfg(all(not(chaos_lvgl8), chaos_target_generated))]
unsafe extern "C" fn rename_local(owner: u32, text: *const u8, length: u32) -> i32 {
    if owner_index(owner).is_none()
        || !(STARTING.is_some_and(|(_, id)| id == owner) || cube_pages::event_owner(owner))
    {
        return -13;
    }
    if length > 31 || (length != 0 && text.is_null()) {
        return -22;
    }
    let name = if length == 0 {
        &[]
    } else {
        core::slice::from_raw_parts(text, length as usize)
    };
    crate::local_name::request(owner, name)
}

#[cfg(all(chaos_n67_scoped_files, not(chaos_scoped_files)))]
unsafe extern "C" fn n67_local_name(owner: u32, out: *mut u8, capacity: u32) -> i32 {
    if !is_ui_owner() || !cube_pages::callback_owner(owner) {
        return -13;
    }
    platform::n67_radio::snapshot(out, capacity)
}

#[cfg(all(chaos_n67_scoped_files, not(chaos_scoped_files)))]
unsafe extern "C" fn n67_rename_local(owner: u32, text: *const u8, length: u32) -> i32 {
    if owner_index(owner).is_none()
        || !(STARTING.is_some_and(|(_, id)| id == owner) || cube_pages::event_owner(owner))
    {
        return -13;
    }
    if length > 31 || (length != 0 && text.is_null()) {
        return -22;
    }
    let name = if length == 0 {
        &[]
    } else {
        core::slice::from_raw_parts(text, length as usize)
    };
    platform::n67_radio::rename(owner, name)
}

static BACKOFF_OWNER: AtomicU32 = AtomicU32::new(0);

pub(crate) fn idle_backoff_requested() -> bool {
    BACKOFF_OWNER.load(Ordering::Acquire) != 0
}

extern "C" fn idle_backoff(owner: u32, enabled: u32) -> i32 {
    if owner_index(owner).is_none()
        || !unsafe { STARTING.is_some_and(|(_, id)| id == owner) || cube_pages::event_owner(owner) }
    {
        return -13;
    }
    if enabled > 1 {
        return -22;
    }
    let current = BACKOFF_OWNER.load(Ordering::Acquire);
    if current != 0 && current != owner {
        return -16;
    }
    BACKOFF_OWNER.store(owner * enabled, Ordering::Release);
    0
}

unsafe fn release_system(owner: u32) {
    #[cfg(chaos_application_service)]
    crate::fps::release(owner);
    #[cfg(chaos_application_service)]
    gnss::release(owner);
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    platform::p67_apps::release_reader(owner);
    let _ = BACKOFF_OWNER.compare_exchange(owner, 0, Ordering::AcqRel, Ordering::Acquire);
    if let Some((other, original)) = ROTATION_OWNER {
        if other == owner && platform::rotation::set(original) == 0 {
            ROTATION_OWNER = None;
        }
    }
}

extern "C" fn open_page(owner: u32, page: u32) -> i32 {
    if !is_ui_owner() {
        return -13;
    }
    unsafe { cube_pages::request_page(owner, page) }
}

extern "C" fn redraw(owner: u32) {
    if is_ui_owner() {
        unsafe {
            cube_pages::request_redraw(owner);
        }
    }
}

static NEXT_OWNER: AtomicU32 = AtomicU32::new(1);
static UI_OWNER: AtomicUsize = AtomicUsize::new(0);
static MAILBOXES: [Mailbox; COUNT] = [const { Mailbox::new() }; COUNT];

// Only dispatch_ui accesses these tables. Each host table has a stable address
// from activation until its module successfully releases callbacks.
static mut HOSTS: [HostV1; COUNT] = [const { HostV1::new(0, false) }; COUNT];
static mut SLOTS: [Slot; COUNT] = [Slot::Disabled; COUNT];

#[derive(Clone, Copy)]
enum Slot {
    Disabled,
    Active(Resident),
    CleanupFailed,
}

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Enable(Resident),
    Disable,
}

#[derive(Clone, Copy)]
pub(crate) enum Outcome {
    Active,
    Disabled,
    ActivationFailed,
    DeactivationFailed,
    RestartRequired,
}

struct Mailbox {
    state: AtomicU8,
    action: UnsafeCell<Action>,
    outcome: UnsafeCell<Outcome>,
}

// The worker writes action only while idle. The UI thread claims it before
// reading it, then publishes outcome. The worker reads outcome before reuse.
unsafe impl Sync for Mailbox {}

impl Mailbox {
    fn finish(&self, _index: usize) {
        self.state.store(FINISHED, Ordering::Release);
        #[cfg(chaos_connect_plugin)]
        crate::cube_intake::ui_finished(_index);
    }

    const fn new() -> Self {
        Self {
            state: AtomicU8::new(IDLE),
            action: UnsafeCell::new(Action::Disable),
            outcome: UnsafeCell::new(Outcome::Disabled),
        }
    }
}

pub(crate) unsafe fn start() -> *mut c_void {
    UI_OWNER.store(calling_task(), Ordering::Release);
    platform::lv_timer_create(dispatch_ui, UI_POLL_MS, ptr::null_mut())
}

pub(crate) fn is_ui_owner() -> bool {
    let owner = UI_OWNER.load(Ordering::Acquire);
    owner != 0 && calling_task() == owner
}

/// Only native UI lifecycle callbacks and the Cube UI timer call this.
pub(crate) unsafe fn active(index: usize) -> Option<(Resident, u32)> {
    if index >= COUNT {
        return None;
    }
    let slot = ptr::addr_of!(SLOTS).cast::<Slot>().add(index).read();
    if let Slot::Active(resident) = slot {
        let host = ptr::addr_of!(HOSTS).cast::<HostV1>().add(index);
        return Some((resident, (*host).owner));
    }
    None
}

/// Only the Core worker submits, cancels, and collects these requests.
pub(crate) fn submit(index: usize, action: Action) -> bool {
    let mailbox = &MAILBOXES[index];
    if mailbox.state.load(Ordering::Acquire) != IDLE {
        return false;
    }
    unsafe { mailbox.action.get().write(action) };
    mailbox.state.store(QUEUED, Ordering::Release);
    true
}

pub(crate) fn cancel(index: usize) -> bool {
    MAILBOXES[index]
        .state
        .compare_exchange(QUEUED, IDLE, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

pub(crate) fn held(index: usize) -> bool {
    MAILBOXES[index].state.load(Ordering::Acquire) == HELD
}

pub(crate) fn take_result(index: usize) -> Option<Outcome> {
    let mailbox = &MAILBOXES[index];
    if mailbox.state.load(Ordering::Acquire) != FINISHED {
        return None;
    }
    let result = unsafe { mailbox.outcome.get().read() };
    mailbox.state.store(IDLE, Ordering::Release);
    Some(result)
}

unsafe extern "C" fn dispatch_ui(_timer: *mut c_void) {
    #[cfg(chaos_application_service)]
    gnss::tick();
    #[cfg(chaos_target_generated)]
    {
        crate::touch_palm::sync_consent();
        if crate::navigation::check_consent(true) {
            return;
        }
    }
    #[cfg(any(chaos_surface_services, chaos_p65))]
    crate::cube_development::capture::refresh();
    #[cfg(chaos_application_service)]
    crate::fps::maintain();
    #[cfg(chaos_n67)]
    platform::watch_display::poll();
    // Input retirement must run even during a page transition.
    #[cfg(any(chaos_surface_services, chaos_p65))]
    crate::cube_development::maintain_pointer();
    #[cfg(any(chaos_surface_services, chaos_p65))]
    {
        if !crate::page_transition::animating() {
            // These are launcher decorations, not input or owner lifetimes.
            // Yield to foreground scrolling, but give long flings a bounded
            // maintenance pass every fourth poll. Theme jobs keep their deadlines.
            static mut SKIPPED: u8 = 0;
            if crate::scroll_indicator::moving() && SKIPPED < 3 {
                SKIPPED += 1;
            } else {
                SKIPPED = 0;
                platform::watch_display::grid::poll();
                crate::cube_development::background::tick();
                #[cfg(chaos_application_service)]
                platform::p67_display::control::tick();
            }
            platform::watch_display::theme::tick();
        }
    }
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    {
        #[cfg(chaos_application_service)]
        crate::screen_timeout::transfer::tick();
        local::tick();
    }
    #[cfg(chaos_connect_plugin)]
    crate::connect::plugin::settings::tick();
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    platform::p67_apps::tick();
    #[cfg(all(not(chaos_lvgl8), chaos_target_generated))]
    if let Some(owner) = crate::local_name::poll() {
        cube_pages::refresh_owner(owner);
    }
    // A backlog of freshly verified Full modules must not monopolize a frame.
    // Leave the rest queued for the existing UI timer; do not delay teardown.
    #[cfg(chaos_target_generated)]
    let mut budget = crate::homepage::activation_budget();
    for (index, mailbox) in MAILBOXES.iter().enumerate() {
        if held(index) && crate::cube_intake::modules_allowed() {
            mailbox.state.store(QUEUED, Ordering::Release);
        }
        if mailbox.state.load(Ordering::Acquire) == RELEASING
            || mailbox
                .state
                .compare_exchange(QUEUED, RUNNING, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            let action = mailbox.action.get().read();
            if matches!(action, Action::Enable(_))
                && !crate::cube_intake::modules_allowed()
                && active(index).is_none()
            {
                mailbox.state.store(HELD, Ordering::Release);
                continue;
            }
            #[cfg(all(not(chaos_lvgl8), chaos_target_generated))]
            if matches!(action, Action::Disable) {
                if let Some((_, owner)) = active(index) {
                    match crate::local_name::release(owner) {
                        None => {
                            mailbox.state.store(RELEASING, Ordering::Release);
                            continue;
                        }
                        Some(false) => {
                            mailbox.outcome.get().write(Outcome::DeactivationFailed);
                            mailbox.finish(index);
                            continue;
                        }
                        Some(true) => {}
                    }
                }
            }
            #[cfg(chaos_target_generated)]
            if matches!(action, Action::Enable(_)) {
                if budget == 0 {
                    mailbox.state.store(QUEUED, Ordering::Release);
                    continue;
                }
                budget -= 1;
            }
            mailbox.outcome.get().write(transition(index, action));
            mailbox.finish(index);
        }
    }
    cube_pages::repaint();
    crate::homepage::repaint();
}

unsafe fn transition(index: usize, action: Action) -> Outcome {
    let slot = ptr::addr_of_mut!(SLOTS).cast::<Slot>().add(index);
    match (slot.read(), action) {
        (Slot::CleanupFailed, _) => Outcome::RestartRequired,
        (Slot::Active(_), Action::Enable(_)) => Outcome::Active,
        (Slot::Disabled, Action::Disable) => Outcome::Disabled,
        (Slot::Active(resident), Action::Disable) => {
            STOPPING = (*ptr::addr_of!(HOSTS).cast::<HostV1>().add(index)).owner;
            let status = (resident.deactivate)();
            STOPPING = 0;
            if status != 0 {
                return Outcome::DeactivationFailed;
            }
            let host = ptr::addr_of!(HOSTS).cast::<HostV1>().add(index);
            crate::cube_input::remove(index, (*host).owner);
            cube_readouts::remove(index);
            release_system((*host).owner);
            platform::about::remove((*host).owner);
            slot.write(Slot::Disabled);
            cube_pages::mark_changed(index);
            Outcome::Disabled
        }
        (Slot::Disabled, Action::Enable(resident)) => {
            let Ok(owner) = NEXT_OWNER.try_update(Ordering::Relaxed, Ordering::Relaxed, |owner| {
                owner.checked_add(1)
            }) else {
                return Outcome::RestartRequired;
            };
            let host = ptr::addr_of_mut!(HOSTS).cast::<HostV1>().add(index);
            host.write(HostV1::new(owner, resident.resource_sampler));
            STARTING = Some((index, owner));
            ACTIVATING_IMAGE = Some(resident);
            let activated = crate::cube_input::activate(index, owner, resident, || {
                cube_readouts::activate(index, owner, resident, || (resident.activate)(host.cast()))
            });
            STARTING = None;
            ACTIVATING_IMAGE = None;
            if activated == 0 {
                slot.write(Slot::Active(resident));
                cube_pages::mark_changed(index);
                return Outcome::Active;
            }
            release_system(owner);
            platform::about::remove(owner);
            STOPPING = owner;
            let stopped = (resident.deactivate)();
            STOPPING = 0;
            if stopped != 0 {
                slot.write(Slot::CleanupFailed);
                return Outcome::RestartRequired;
            }
            Outcome::ActivationFailed
        }
    }
}
