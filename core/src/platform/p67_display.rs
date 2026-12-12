//! 3.101.043 only. UI owner except the read-only screen-state byte and VFS.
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
        let get: unsafe extern "C" fn() -> u32 = mem::transmute(SYMBOLS.launcher_layout_get);
        let current = get();
        if current > 2 {
            return -95;
        }
        if preference < 0 || preference == current as i32 {
            return current as i32;
        }
        let set: unsafe extern "C" fn(u32, u32) -> u32 =
            mem::transmute(SYMBOLS.launcher_layout_set);
        if set(preference as u32, 1) == 1 && get() == preference as u32 {
            preference
        } else {
            -5
        }
    }
}

pub(crate) fn power() -> u8 {
    unsafe { ptr::read_volatile(SYMBOLS.power_state as *const u8) }
}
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
    let get: unsafe extern "C" fn() -> u32 = mem::transmute(SYMBOLS.battery_level);
    let n = get();
    if n <= 100 {
        n
    } else {
        0
    }
}
pub(crate) unsafe fn seek(fd: i32, offset: u32) -> bool {
    let f: unsafe extern "C" fn(i32, i64, u32) -> i64 = mem::transmute(SYMBOLS.capture_lseek);
    f(fd, offset as i64, 0) == offset as i64
}
pub(crate) unsafe fn ioctl(fd: i32, request: u32, arg: usize) -> i32 {
    let f: unsafe extern "C" fn(i32, u32, usize) -> i32 = mem::transmute(SYMBOLS.nuttx_ioctl);
    f(fd, request, arg)
}
pub(crate) const FRAME_SIZE: usize = 336 * 480 * 3;
pub(crate) unsafe fn snapshot(frame: &mut [u8; FRAME_SIZE]) -> bool {
    let fd = platform::fs_open(b"/dev/fb0\0".as_ptr(), platform::O_RDONLY, 0);
    if fd < 0 {
        return false;
    }
    let ok = (|| {
        let mut video = [0u32; 16];
        let mut plane = [0u32; 16];
        if ioctl(fd, 0x2801, video.as_mut_ptr() as usize) < 0
            || ioctl(fd, 0x2802, plane.as_mut_ptr() as usize) < 0
        {
            return false;
        }
        let stride = plane[2] & 0xffff;
        if video[0] & 255 != 12
            || video[0] >> 16 != 336
            || video[1] & 65535 != 480
            || stride != 1008
            || plane[2] >> 24 != 24
            || plane[5] != 0
        {
            return false;
        }
        let Some(offset) = plane[6].checked_mul(stride) else {
            return false;
        };
        if offset
            .checked_add(FRAME_SIZE as u32)
            .is_none_or(|n| n > plane[1])
            || !seek(fd, offset)
        {
            return false;
        }
        let mut used = 0;
        while used < frame.len() {
            let remain = frame.len() - used;
            let n = platform::fs_read(fd, frame.as_mut_ptr().add(used).cast(), remain as u32);
            if n <= 0 || n as usize > remain {
                return false;
            }
            used += n as usize;
        }
        true
    })();
    platform::fs_close(fd) == 0 && ok
}

pub(crate) unsafe fn toggle_mute() -> i32 {
    let get: unsafe extern "C" fn() -> u32 = mem::transmute(SYMBOLS.mute_get);
    let set: unsafe extern "C" fn(u32) = mem::transmute(SYMBOLS.mute_set);
    let old = get();
    if old > 1 {
        return -95;
    }
    set(old ^ 1);
    if get() == old ^ 1 {
        0
    } else {
        -5
    }
}

pub(crate) unsafe fn return_home() -> i32 {
    let slot = ptr::read_volatile(SYMBOLS.home_request_slot as *const usize);
    if slot & 1 == 0 || !(0x0c0c0001..0x0cde8190).contains(&slot) {
        return -19;
    }
    let prepare: unsafe extern "C" fn(u32) = mem::transmute(SYMBOLS.home_prepare);
    let request: unsafe extern "C" fn(u32) = mem::transmute(slot);
    prepare(0);
    request(0);
    0
}
