// SPDX-License-Identifier: Apache-2.0
//! Native LVGL 9 virtual pointer, packed input and arc ABI. Called on the UI owner.
use super::{data_range, ioctl, platform, SYMBOLS as S};
use chaos_ui::cursor::CursorBackend;
use core::{ffi::c_void, mem::transmute, ptr};
type Obj = *mut c_void;
type Reader = unsafe extern "C" fn(u32, Obj);
#[path = "cursor_diag.rs"]
pub(crate) mod diag;

// The 031 indev has a smaller header. Its packet, arc and timer formats
// are independently verified against the 031 AP and ROM.
const DISPLAY: u32 = if cfg!(chaos_p65) { 0x20 } else { 0x24 };
const TIMER: u32 = DISPLAY + 4;
const PRESSED: u32 = if cfg!(chaos_p65) { 8 } else { 12 };

pub(crate) unsafe fn release(input: u32) {
    diag::add(diag::RESET_CALLS, 1);
    let reset: unsafe extern "C" fn(u32, u32) = transmute(S.pointer_reset);
    reset(input, 0);
}
#[cfg(chaos_p67_v4)]
#[path = "cursor_v4.rs"]
mod v4;
#[cfg(chaos_p67_v4)]
pub(crate) use v4::{create, destroy};
#[cfg(not(chaos_p67_v4))]
pub(crate) unsafe fn destroy(input: u32) {
    let delete: unsafe extern "C" fn(u32) = transmute(S.pointer_delete);
    release(input);
    delete(input);
}
pub(crate) unsafe fn set_period(timer: u32, period: u32) -> bool {
    if !data_range(timer as usize, 20) {
        return false;
    }
    let t = timer as *const u32;
    if ptr::read_volatile(t) != period {
        let change: unsafe extern "C" fn(u32, u32) = transmute(S.pointer_period);
        change(timer, period);
    }
    ptr::read_volatile(t) == period
}
pub(crate) unsafe fn cadence(input: u32, ms: u32) -> bool {
    data_range(input as usize, TIMER as usize + 4)
        && set_period(ptr::read_volatile((input + TIMER) as *const u32), ms)
}
#[cfg(not(chaos_p67_v4))]
pub(crate) unsafe fn create(callback: Reader) -> Option<u32> {
    let new: unsafe extern "C" fn() -> u32 = transmute(S.pointer_create);
    let kind: unsafe extern "C" fn(u32, u32) = transmute(S.pointer_type);
    let bind: unsafe extern "C" fn(u32, Reader) = transmute(S.pointer_reader);
    let input = new();
    if !data_range(input as usize, if cfg!(chaos_p65) { 0xc0 } else { 0xcc }) {
        return None;
    }
    if !cadence(input, 20) {
        destroy(input);
        return None;
    }
    kind(input, 1);
    bind(input, callback);
    Some(input)
}
pub(crate) unsafe fn touching(input: u32) -> bool {
    let next: unsafe extern "C" fn(u32) -> u32 = transmute(S.pointer_next);
    let display = ptr::read_volatile((input + DISPLAY) as *const u32);
    let mut at = next(0);
    for _ in 0..16 {
        if at == 0 {
            return false;
        }
        if !data_range(at as usize, 0x28) {
            return true;
        }
        if at != input
            && ptr::read_volatile(at as *const u8) == 1
            && ptr::read_volatile((at + DISPLAY) as *const u32) == display
            && ptr::read_volatile((at + PRESSED) as *const u8) == 1
        {
            return true;
        }
        at = next(at);
    }
    at != 0
}
#[repr(C)]
#[derive(Default)]
pub(crate) struct Packet {
    pub x: i32,
    pub y: i32,
    key: u32,
    button: u32,
    encoder: i16,
    pub state: u8,
    again: u8,
    // Native v4 reads four additional zero-initialized fields after the
    // common prefix. Keep the two target packet sizes independently checked.
    #[cfg(chaos_p67_v4)]
    extra: [u32; 4],
}
const _: () = {
    assert!(core::mem::offset_of!(Packet, state) == 18);
    assert!(core::mem::offset_of!(Packet, again) == 19);
    assert!(core::mem::size_of::<Packet>() == if cfg!(chaos_p67_v4) { 36 } else { 20 });
};

// .031/043 use the 24-byte gyro event (timestamp, x/y/z, temperature).
// Newer sensor_gyro also carries int32 status, making the event 32 bytes.
// The leading timestamp and x/y/z layout is identical; accept both sizes.
// The .031 AP C4D4340 checks file flag bit 6 before waiting. C605B68
// forwards a scalar interval to 0xA81.
pub(crate) unsafe fn open() -> i32 {
    let paths = [
        b"/dev/uorb/sensor_gyro0\0".as_slice(),
        b"/dev/uorb/sensor_gyro\0".as_slice(),
    ];
    for (index, path) in paths.iter().enumerate() {
        diag::add(diag::OPEN_CALLS, 1);
        let fd = platform::fs_open(path.as_ptr(), platform::O_RDONLY | 0x40, 0);
        if fd >= 0 {
            diag::set(diag::OPEN_FD, fd as u32);
            diag::set(diag::OPEN_PATH_INDEX, index as u32);
            // 4.103.053 does not accept the legacy scalar interval ioctl on every
            // sensor HAL build. Keep the subscribed fd and use its default cadence
            // instead of closing the only usable gyro stream.
            let rc = ioctl(fd, 0xa81, 20_000);
            diag::set(diag::IOCTL_RC, rc as u32);
            diag::flush();
            return fd;
        }
        let errno: unsafe extern "C" fn() -> *const i32 = transmute(S.nuttx_errno_location);
        let code = errno().read().unsigned_abs();
        if index == 0 {
            diag::set(diag::OPEN_ERR_0, code);
        } else {
            diag::set(diag::OPEN_ERR_1, code);
        }
    }
    diag::set(diag::OPEN_FD, u32::MAX);
    diag::flush();
    -1
}
pub(crate) enum Sample {
    New([u32; 5]),
    Empty,
    Backlog,
    Fault,
}
pub(crate) fn timestamp(raw: &[u32; 5]) -> u64 {
    u64::from(raw[0]) | u64::from(raw[1]) << 32
}
unsafe fn read_size(fd: i32, event: &mut [u32; 8], bytes: u32) -> i32 {
    let mut size = platform::fs_read(fd, event.as_mut_ptr().cast(), bytes);
    if size == -1 {
        let errno: unsafe extern "C" fn() -> *const i32 = transmute(S.nuttx_errno_location);
        size = -errno().read().saturating_abs();
    }
    size
}

pub(crate) unsafe fn poll(fd: i32) -> Sample {
    let call = diag::add(diag::POLL_CALLS, 1);
    let mut newest: Option<[u32; 5]> = None;
    for _ in 0..8 {
        let mut event = [0u32; 8];
        // 053 AP metadata (0xCD3EDC) confirms sensor_gyro esize=32. NuttX
        // returns zero when a readable event is larger than the supplied
        // buffer, so a 24-byte probe would look like "no data" forever.
        // Read the firmware's native event size first on v4; 043 keeps 24.
        let mut size = read_size(fd, &mut event, if cfg!(chaos_p67_v4) { 32 } else { 24 });
        if size == -22 {
            size = read_size(fd, &mut event, if cfg!(chaos_p67_v4) { 24 } else { 32 });
            if size == -22 {
                // Be tolerant of a packed 28-byte variant as well.
                size = read_size(fd, &mut event, 28);
            }
        }
        let reads = diag::add(diag::READ_ATTEMPTS, 1);
        diag::set(diag::LAST_READ_SIZE, size as u32);
        if reads == 1 || (diag::get(diag::FIRST_READ_SIZE) == 0 && size != 0) {
            diag::set(diag::FIRST_READ_SIZE, size as u32);
        }
        match size {
            -4 => continue,
            0 | -11 | -61 => {
                diag::set(diag::LAST_POLL_RESULT, size as u32);
                let outcome = if let Some(packet) = newest {
                    if diag::add(diag::POLL_NEW, 1) == 1 {
                        diag::set(diag::FIRST_TS_LOW, packet[0]);
                        diag::set(diag::FIRST_TS_HIGH, packet[1]);
                        diag::set(diag::FIRST_X_BITS, packet[2]);
                        diag::set(diag::FIRST_Y_BITS, packet[3]);
                        diag::set(diag::FIRST_Z_BITS, packet[4]);
                        diag::set(diag::FIRST_TEMP_BITS, event[5]);
                        diag::set(diag::FIRST_STATUS, event[6]);
                    }
                    Sample::New(packet)
                } else {
                    diag::add(diag::POLL_EMPTY, 1);
                    Sample::Empty
                };
                if call == 1 || call % 32 == 0 {
                    diag::flush();
                }
                return outcome;
            }
            24..=32 => {
                let packet = [event[0], event[1], event[2], event[3], event[4]];
                if newest
                    .as_ref()
                    .is_none_or(|p| timestamp(&packet) > timestamp(p))
                {
                    diag::set(diag::LAST_TS_LOW, packet[0]);
                    diag::set(diag::LAST_TS_HIGH, packet[1]);
                    newest = Some(packet)
                }
            }
            _ => {
                diag::add(diag::POLL_FAULT, 1);
                diag::set(diag::LAST_POLL_RESULT, size as u32);
                diag::flush();
                return Sample::Fault;
            }
        }
    }
    diag::add(diag::POLL_BACKLOG, 1);
    diag::set(diag::LAST_POLL_RESULT, 8);
    if call == 1 || call % 32 == 0 {
        diag::flush();
    }
    Sample::Backlog
}

unsafe fn style(obj: Obj, key: u32, value: u32, part: u32) {
    #[cfg(chaos_p65)]
    let address = S.lv_obj_set_local_style_prop;
    #[cfg(not(chaos_p65))]
    let address = S.home_style_set;
    let set: unsafe extern "C" fn(Obj, u32, u32, u32) = transmute(address);
    set(obj, key, value, part);
}
unsafe fn arc(parent: Obj, width: i32, color: u32) -> Obj {
    let make: unsafe extern "C" fn(Obj) -> Obj = transmute(S.cursor_arc_create);
    let a = make(parent);
    if !data_range(a as usize, 0x48) || a.cast::<usize>().read_volatile() != S.cursor_arc_class {
        return ptr::null_mut();
    }
    platform::object_remove_styles(a);
    for (key, value) in [(80, width as u32), (82, color), (83, 255)] {
        style(a, key, value, 0x20000)
    }
    style(a, 95, 0, 0x30000);
    // Own the arc object. Avoid the native setters' hard-float register ABI.
    for (off, bits) in [(0x34, 0), (0x38, 90f32.to_bits()), (0x40, 0), (0x44, 0)] {
        a.byte_add(off).cast::<u32>().write_volatile(bits);
    }
    a
}
unsafe fn sweep(a: Obj, pct: u32) {
    // The Core KO has no floating-point runtime. Bake the 101 IEEE-754
    // encodings at compile time instead of pulling in soft-float helpers.
    const ANGLES: [u32; 101] = {
        let mut table = [0; 101];
        let mut i = 0;
        while i < table.len() {
            table[i] = (90.0f32 + i as f32 * 3.6).to_bits();
            i += 1;
        }
        table
    };
    a.byte_add(0x3c)
        .cast::<u32>()
        .write_volatile(ANGLES[pct.min(100) as usize]);
    let redraw: unsafe extern "C" fn(Obj) = transmute(S.surface_invalidate);
    redraw(a);
}
unsafe fn outline(obj: Obj, width: i32, color: u32) {
    for (k, v) in [(48, width as u32), (49, color), (50, 255)] {
        style(obj, k, v, 0)
    }
}
unsafe fn opacity(obj: Obj, v: u8) {
    platform::lv_obj_set_style_bg_opa(obj, v, 0)
}
pub(crate) unsafe fn discard(obj: Obj) {
    crate::motion::forget_tree(obj);
    platform::lvx_object_delete(obj);
}
pub(crate) const BACKEND: CursorBackend = CursorBackend {
    arc,
    sweep,
    outline,
    opacity,
    discard,
};
