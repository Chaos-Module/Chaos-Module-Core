// SPDX-License-Identifier: Apache-2.0
//! P65 .031 UI-thread services. Query the live device tree on each use.
use crate::{generated_symbols::SYMBOLS, platform};
use core::{ffi::c_void, mem::transmute, ptr};
use core::sync::atomic::{AtomicBool, Ordering};

static LEGACY_PROJECT: AtomicBool = AtomicBool::new(false);

/// Pin this boot to the same profile slot verified by the installer. Never
/// interpret file contents as a path or switch a running UI during an update.
pub(crate) fn select_project() -> bool {
    let mut slot = [0; 2];
    let n = unsafe {
        crate::io::chaos_fs_read(b"/data/chaos/installer.slot\0".as_ptr(), slot.as_mut_ptr(), 2)
    };
    if n != 1 || !matches!(slot[0], b'0' | b'1') {
        return false;
    }
    LEGACY_PROJECT.store(slot[0] == b'1', Ordering::Release);
    true
}

pub(crate) fn legacy_project() -> bool {
    LEGACY_PROJECT.load(Ordering::Acquire)
}

pub(crate) use super::framebuffer::{ioctl, power, seek};
#[path = "p67_display/cursor.rs"]
pub(crate) mod cursor;
#[path = "p67_display/thumbnail.rs"]
mod thumbnail;
pub(crate) use thumbnail::{clear_dial, copy_dial, thumbnail};
#[path = "p67_display/layout.rs"]
mod layout;
pub(crate) use layout::launcher;

fn data_range(p: usize, size: usize) -> bool {
    platform::live_record(p as u32, size as u32)
}

pub(crate) unsafe fn layer() -> *mut c_void {
    let default: unsafe extern "C" fn() -> u32 = transmute(SYMBOLS.display_get_default);
    let system: unsafe extern "C" fn(u32) -> u32 = transmute(SYMBOLS.system_layer);
    let display = default();
    if platform::live_record(display, 0x2c8) {
        let root = system(display);
        if platform::live_record(root, 0x34) {
            return root as _;
        }
    }
    ptr::null_mut()
}

pub(crate) unsafe fn top_page() -> u32 {
    let manager = SYMBOLS.activity_manager as *const u16;
    let groups = manager.read_volatile();
    let pages = manager.add(1).read_volatile();
    if groups == 0 || groups > pages || pages > 256 {
        return 0;
    }
    let lookup: unsafe extern "C" fn(usize, u32) -> u32 = transmute(SYMBOLS.activity_lookup_page);
    let page = lookup(SYMBOLS.activity_manager, u32::from(pages - 1));
    if platform::live_record(page, 0x34) {
        page
    } else {
        0
    }
}

/// Compare only. Never retain a borrowed activity, view or list node.
pub(crate) unsafe fn cursor_page() -> [u32; 4] {
    let page = top_page();
    if page == 0 {
        return [0; 4];
    }
    let ids = ((page + 20) as *const u32).read_volatile();
    let view = ((page + 48) as *const u32).read_volatile();
    let tail = ((SYMBOLS.activity_manager + 12) as *const u32).read_volatile();
    [page, ids, view, tail]
}

pub(crate) unsafe fn frame_idle() -> bool {
    let get: unsafe extern "C" fn() -> u32 = transmute(SYMBOLS.display_get_default);
    let display = get();
    // ROM 384A72..92/384CB6..C4 marks rendering. 384660 waits for
    // tasks at +100 of the 120-byte layer allocated by ROM 374C76.
    if !platform::live_record(display, 0x2a4)
        || ((display + 58) as *const u8).read_volatile() & 2 != 0
    {
        return false;
    }
    let mut layer = ((display + 0x2a0) as *const u32).read_volatile();
    for _ in 0..16 {
        if layer == 0 {
            return true;
        }
        if !platform::live_record(layer, 120) || ((layer + 100) as *const u32).read_volatile() != 0
        {
            return false;
        }
        layer = ((layer + 108) as *const u32).read_volatile();
    }
    false
}
pub(crate) unsafe fn battery_reading() -> Option<u32> {
    let get: unsafe extern "C" fn() -> u32 = transmute(SYMBOLS.battery_level);
    let value = get();
    (value <= 100).then_some(value)
}
pub(crate) unsafe fn battery() -> u32 {
    battery_reading().unwrap_or(0)
}
pub(crate) unsafe fn return_home() -> i32 {
    let request = (SYMBOLS.home_request_slot as *const usize).read_volatile();
    if request != SYMBOLS.home_request {
        return -19;
    }
    let reset: unsafe extern "C" fn(u32) = transmute(SYMBOLS.home_panels_reset);
    let prepare: unsafe extern "C" fn(u32) = transmute(SYMBOLS.home_prepare);
    let dispatch: unsafe extern "C" fn(u32) = transmute(request);
    reset(0);
    prepare(0);
    dispatch(0);
    0
}
pub(crate) unsafe fn toggle_mute() -> i32 {
    use core::sync::atomic::{AtomicU8, Ordering};
    // Change the runtime playback gate only. Never enable playback against
    // a persistent user preference or overwrite a concurrent native change.
    let get: unsafe extern "C" fn() -> u32 = transmute(SYMBOLS.vibration_disabled);
    let preferred: unsafe extern "C" fn(*const u8, i32) -> i32 =
        transmute(SYMBOLS.property_get_bool);
    let disabled = get();
    if disabled > 1 || (disabled == 1 && preferred(b"persist.vibration_disable\0".as_ptr(), 0) != 0)
    {
        return -95;
    }
    let gate = AtomicU8::from_ptr(SYMBOLS.vibration_runtime_disabled as *mut u8);
    if gate
        .compare_exchange(
            disabled as u8,
            disabled as u8 ^ 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        )
        .is_ok()
        && get() == disabled ^ 1
    {
        0
    } else {
        -5
    }
}
pub(crate) unsafe fn scale_corner(image: *mut c_void, zoom: i32) {
    // AP[37B460..37B480] and ROM 37EE48..37EEBE: local transform
    // scales and pivot. Keep the docked corner fixed as the fan grows.
    for (key, value) in [(111, 0), (112, 0), (108, zoom as u32), (109, zoom as u32)] {
        home::set(image as u32, key, value);
    }
}

#[path = "p67_display/grid.rs"]
pub(crate) mod grid;
#[path = "p67_display/home.rs"]
pub(crate) mod home;
#[path = "p67_display/theme.rs"]
pub(crate) mod theme;
#[path = "p67_display/texture.rs"]
pub(crate) mod texture;

fn resource_range(src: u32, len: usize) -> bool {
    platform::p67_memory::readable(src, len as u32)
}

unsafe fn verified_grid(root: u32) -> u32 {
    if !data_range(root as usize, 64) {
        return 0;
    }
    let grid = (SYMBOLS.launcher_grid_slot as *const u32).read_volatile();
    if home::contains(root, grid) && grid::matches_grid(grid) {
        grid
    } else {
        0
    }
}

pub(crate) unsafe fn launcher_root() -> *mut c_void {
    let root = home::launcher_view();
    if verified_grid(root) != 0 {
        root as _
    } else {
        ptr::null_mut()
    }
}

unsafe fn retained_grid() -> u32 {
    let active = verified_grid(home::launcher_view());
    if active != 0 {
        return active;
    }
    // The native page reparents the grid on exit. Revalidate its parking
    // container before restoring or consulting the retained grid.
    let parked = (SYMBOLS.launcher_parking_slot as *const u32).read_volatile();
    if home::object(parked) {
        verified_grid(parked)
    } else {
        0
    }
}

pub(crate) unsafe fn fit_backdrop(image: *mut c_void) {
    fit_image(image, 256);
}
pub(crate) unsafe fn fit_image(image: *mut c_void, zoom: i32) {
    let order: unsafe extern "C" fn(*mut c_void, i32) = transmute(SYMBOLS.child_move);
    platform::lvx_object_add_flag(image, platform::LV_OBJ_FLAG_FLOATING);
    platform::lvx_object_align(image, platform::LV_ALIGN_TOP_LEFT, 0, 0);
    scale_corner(image, zoom);
    order(image, 0);
}
