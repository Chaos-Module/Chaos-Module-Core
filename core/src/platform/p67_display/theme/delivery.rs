//! Compatibility with the local P67 font watchface. It first reads a 192-byte
//! status, writes a slot file and its catalog, then retries one four-word
//! request. No legacy installation, module, path or executable API is exposed.
//! Like the font manager itself, all state below belongs to the LVGL task.
use super::{
    cube_runtime,
    platform::local_device::{self, FileOperations},
    STATE,
};
use core::{ffi::c_void, ptr};

const PATH: &[u8] = b"/dev/chaos\0";
const SIZE: usize = 192;
static OPS: FileOperations = FileOperations {
    open: Some(open),
    close: Some(close),
    read: Some(read),
    write,
    unused: [0; 8],
};
static mut REGISTERED: bool = false;
// Vela opens a temporary file object, then transfers it into the fd table.
// Its address is not a durable stream identity. Admit one UI-owner stream.
static mut OPEN: bool = false;
static mut OFFSET: usize = 0;
static mut REQUEST: u8 = 0;
static mut REPLY: [u8; SIZE] = [0; SIZE];

pub(super) unsafe fn attach() {
    // Never displace an existing endpoint. The regular appearance page and
    // the current delivery format work independently of this optional port.
    if !REGISTERED {
        REGISTERED = local_device::register(PATH, &OPS);
    }
}
pub(super) unsafe fn cancel_receipt() {
    REQUEST = 0;
}
pub(super) unsafe fn stop() {
    OPEN = false;
    REQUEST = 0;
    OFFSET = 0;
}

fn owner() -> bool {
    cube_runtime::is_ui_owner()
        && unsafe { REGISTERED && STATE[0].owner != 0 && cube_runtime::live_owner(STATE[0].owner) }
}
fn buffer(p: usize, n: usize) -> bool {
    super::super::data_range(p & !3, n + (p & 3))
}
extern "C" fn open(f: *mut c_void) -> i32 {
    if f.is_null() || !owner() {
        return -19;
    }
    unsafe {
        if OPEN {
            return -16;
        }
        OPEN = true;
        OFFSET = 0;
    }
    0
}
extern "C" fn close(f: *mut c_void) -> i32 {
    if !cube_runtime::is_ui_owner() || f.is_null() {
        return -13;
    }
    unsafe {
        if !OPEN {
            return -9;
        }
        OPEN = false;
    }
    0
}

extern "C" fn read(f: *mut c_void, out: *mut u8, len: u32) -> i32 {
    if !owner() || f.is_null() {
        return -19;
    }
    unsafe {
        if !OPEN {
            return -9;
        }
        let n = (SIZE - OFFSET).min(len as usize);
        if n == 0 {
            return 0;
        }
        if !buffer(out as usize, n) {
            return -14;
        }
        if OFFSET == 0 {
            let s = STATE[0];
            // The old script overwrites a same-name file *before* sending its
            // request. Do not grant an initial handshake over a live typeface.
            // The response to an accepted job is consumed once by its sender.
            let slot = if REQUEST != 0
                && (s.selected == REQUEST || s.starting && s.job == Some(REQUEST))
            {
                REQUEST
            } else if s.selected == 0 && (s.job.is_none() || s.job == Some(REQUEST)) {
                0
            } else {
                return -16;
            };
            let data = &mut *ptr::addr_of_mut!(REPLY);
            data.fill(0);
            data[..4].copy_from_slice(&0x53484332u32.to_le_bytes());
            data[46 * 4] = slot;
        }
        ptr::copy_nonoverlapping(ptr::addr_of!(REPLY).cast::<u8>().add(OFFSET), out, n);
        OFFSET += n;
        if OFFSET == SIZE && REPLY[46 * 4] != 0 {
            REQUEST = 0;
        }
        n as i32
    }
}

extern "C" fn write(f: *mut c_void, src: *const u8, len: u32) -> i32 {
    if !owner() || f.is_null() {
        return -19;
    }
    if len != 16 || !buffer(src as usize, 16) {
        return -22;
    }
    unsafe {
        if !OPEN || OFFSET != 0 {
            return -9;
        }
        let [magic, family, op, slot] = src.cast::<[u32; 4]>().read_unaligned();
        if (magic, family, op) != (0x53484331, 2, 0x30) || !(1..=8).contains(&slot) {
            return -22;
        }
        let slot = slot as u8;
        let s = STATE[0];
        if REQUEST == slot && (s.selected == slot || s.job == Some(slot)) {
            OFFSET = SIZE;
            return 16;
        }
        if s.selected != 0 || s.job.is_some() {
            return -16;
        }
        // No filesystem work in a driver callback. The next UI-owner tick
        // resolves the catalog and validates the SFNT before acknowledging.
        super::queue(0, slot);
        REQUEST = slot;
        OFFSET = SIZE;
    }
    16
}
