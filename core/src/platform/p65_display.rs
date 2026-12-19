// SPDX-License-Identifier: Apache-2.0
//! P65 .031 UI-thread services. Query the live device tree on each use.
use crate::{generated_symbols::SYMBOLS, platform};
use core::{ffi::c_void, mem::transmute, ptr};

pub(crate) use super::framebuffer::{ioctl, power};
#[path = "p67_display/cursor.rs"]
pub(crate) mod cursor;
#[path = "p67_display/thumbnail.rs"]
mod thumbnail;
pub(crate) use thumbnail::thumbnail;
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

pub(crate) mod home {
    use super::*;
    pub(crate) unsafe fn drop_image(image: u32) {
        let drop: unsafe extern "C" fn(u32) = transmute(SYMBOLS.image_cache_drop);
        drop(image);
    }
    pub(crate) unsafe fn clean<T>(p: *const T) {
        let clean: unsafe extern "C" fn(u32, *const u8, u32) -> i32 =
            transmute(SYMBOLS.home_cache_clean);
        clean(1, p.cast(), core::mem::size_of::<T>() as u32);
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
    }
    pub(crate) unsafe fn set(p: u32, key: u32, value: u32) {
        let style: unsafe extern "C" fn(u32, u32, u32, u32) =
            transmute(SYMBOLS.lv_obj_set_local_style_prop);
        style(p, key, value, 0);
    }
    pub(crate) unsafe fn listen(
        p: u32,
        callback: unsafe extern "C" fn(*mut c_void),
        event: u32,
    ) -> bool {
        platform::subscribe(p as _, callback as *const () as _, event, ptr::null_mut())
    }
}
