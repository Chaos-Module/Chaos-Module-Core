//! P67 display. UI owner except the read-only screen-state byte and VFS.
mod layout;
pub(crate) mod grid;
pub(crate) mod theme;
pub(crate) mod home;
pub(crate) mod texture;
pub(crate) mod cursor;
pub(crate) use super::p67_transitions::{cursor_page, frame_idle};
use crate::{generated_symbols::SYMBOLS, platform};
use core::{ffi::c_void, mem, ptr};
pub(crate) extern "C" fn launcher(owner: u32, preference: i32) -> i32 {
    if !(-1..=2).contains(&preference) {
        return -22;
    }
    unsafe {
        if !crate::cube_runtime::is_ui_owner()
            || !crate::cube_pages::callback_owner(owner)
            || (preference >= 0 && !crate::cube_pages::event_owner(owner))
        {
            return -13;
        }
        let current = layout::preference();
        if current > 2 {
            return -95;
        }
        if preference < 0 || preference == current as i32 {
            return current as i32;
        }
        if layout::select(preference as u32) {
            preference
        } else {
            -5
        }
    }
}

/// Move an already top-left aligned, fixed-size page. On 043 the X setter
/// in lvx_object_align writes local property 8, selector 0. Page surfaces
/// keep their original Y and alignment for their entire lifetime.
#[cfg(chaos_application_service)]
#[inline(always)]
pub(crate) unsafe fn page_x(surface: *mut c_void, x: i32) {
    home::set(surface as u32, 8, x as u32);
}

pub(crate) use super::framebuffer::{ioctl, power, seek};
pub(crate) unsafe fn layer() -> *mut c_void {
    let display: unsafe extern "C" fn() -> *mut c_void =
        mem::transmute(SYMBOLS.display_get_default);
    let sys: unsafe extern "C" fn(*mut c_void) -> *mut c_void =
        mem::transmute(SYMBOLS.system_layer);
    let d = display();
    if d.is_null() {
        ptr::null_mut()
    } else {
        sys(d)
    }
}
pub(crate) unsafe fn page() -> u32 {
    let get: unsafe extern "C" fn() -> *mut c_void = mem::transmute(SYMBOLS.page_root);
    (get() as u32).wrapping_add(ptr::read_volatile(SYMBOLS.dial_visible as *const u8) as u32)
}
pub(crate) unsafe fn battery() -> u32 {
    battery_reading().unwrap_or(0)
}
pub(crate) unsafe fn battery_reading() -> Option<u32> {
    let get: unsafe extern "C" fn() -> u32 = mem::transmute(SYMBOLS.battery_level);
    let n = get();
    (n <= 100).then_some(n)
}
mod vibration;
pub(crate) use vibration::toggle_mute;

pub(crate) unsafe fn return_home() -> i32 {
    let slot = ptr::read_volatile(SYMBOLS.home_request_slot as *const usize);
    let end = 0x0c0c0000 + crate::generated_identity::AP_SIZE_BYTES as usize;
    if slot & 1 == 0 || !(0x0c0c0001..end).contains(&slot) {
        return -19;
    }
    #[cfg(chaos_p67_v4)]
    if slot != SYMBOLS.home_request {
        return -19;
    }
    let prepare: unsafe extern "C" fn(u32) = mem::transmute(SYMBOLS.home_prepare);
    let request: unsafe extern "C" fn(u32) = mem::transmute(slot);
    prepare(0);
    request(0);
    0
}

pub(crate) fn showing_dial() -> bool {
    unsafe { ptr::read_volatile(SYMBOLS.dial_visible as *const u8) == 1 }
}
fn resource_range(src: u32, len: usize) -> bool {
    use crate::generated_identity::AP_SIZE_BYTES;
    let Some(end) = src.checked_add(len as u32) else {
        return false;
    };
    [
        (0x20000000, 0x20160000),
        (0x38000000, 0x3a000000),
        (0x3c000000, 0x3e000000),
        (0x2c0c0000, 0x2c0c0000 + AP_SIZE_BYTES),
        (0x0c0c0000, 0x0c0c0000 + AP_SIZE_BYTES),
    ]
    .iter()
    .any(|&(lo, hi)| src >= lo && end <= hi)
}
fn data_range(p: usize, bytes: usize) -> bool {
    let Some(end) = p.checked_add(bytes) else {
        return false;
    };
    p & 3 == 0 && ((p >= 0x20000000 && end <= 0x20200000) || (p >= 0x30000000 && end <= 0x40000000))
}
pub(crate) unsafe fn launcher_root() -> *mut c_void {
    let root = ptr::read_volatile(SYMBOLS.launcher_root_slot as *const usize);
    let grid = ptr::read_volatile(SYMBOLS.launcher_grid_slot as *const usize);
    if !data_range(root, 64) || !data_range(grid, 64) {
        return ptr::null_mut();
    }
    let count: unsafe extern "C" fn(usize) -> u32 = mem::transmute(SYMBOLS.child_count);
    let at: unsafe extern "C" fn(usize, u32) -> usize = mem::transmute(SYMBOLS.child_at);
    let n = count(root);
    if n > 64
        || !(0..n).any(|i| at(root, i) == grid)
        || !grid::matches_grid(grid as u32)
        || ptr::read_volatile((grid + 4) as *const usize) != root
    {
        return ptr::null_mut();
    }
    root as *mut c_void
}
pub(crate) unsafe fn fit_backdrop(image: *mut c_void) {
    fit_image(image, 256);
}
pub(crate) unsafe fn fit_image(image: *mut c_void, zoom: i32) {
    let order: unsafe extern "C" fn(*mut c_void, i32) = mem::transmute(SYMBOLS.child_move);
    platform::lvx_object_add_flag(image, 1 << 18);
    platform::lvx_object_align(image, platform::LV_ALIGN_TOP_LEFT, 0, 0);
    scale_corner(image, zoom);
    order(image, 0);
}
pub(crate) unsafe fn scale_corner(image: *mut c_void, zoom: i32) {
    let pivot: unsafe extern "C" fn(*mut c_void, i32, i32) = mem::transmute(SYMBOLS.image_pivot);
    let scale: unsafe extern "C" fn(*mut c_void, i32, i32) = mem::transmute(SYMBOLS.image_scale);
    pivot(image, 0, 0);
    scale(image, zoom, zoom);
}

mod thumbnail;
pub(crate) use thumbnail::thumbnail;
