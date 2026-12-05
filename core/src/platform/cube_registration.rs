//! P67 implementation of the public Cube CBR1 registration endpoint.

use crate::cube_abi::{read_descriptor, Registration};
use crate::generated_identity::{RESIDENT_TEXT_ADDRESS_OFFSET, RESIDENT_TEXT_SIZE_OFFSET};
use crate::generated_symbols::SYMBOLS;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::{ffi::c_void, mem, ptr};

const DEVICE: &[u8] = b"/dev/cube\0";

static LOADING_TASK: AtomicUsize = AtomicUsize::new(0);
static CANDIDATE: AtomicUsize = AtomicUsize::new(0);

#[repr(C)]
struct FileOperations {
    open: Option<extern "C" fn(*mut c_void) -> i32>,
    close: Option<extern "C" fn(*mut c_void) -> i32>,
    read: Option<extern "C" fn(*mut c_void, *mut u8, u32) -> i32>,
    write: extern "C" fn(*mut c_void, *const u8, u32) -> i32,
    unused: [usize; 8],
}

static OPERATIONS: FileOperations = FileOperations {
    open: None,
    close: None,
    read: None,
    write: register_descriptor,
    unused: [0; 8],
};

#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(mem::size_of::<FileOperations>() == 48);
    assert!(mem::offset_of!(FileOperations, write) == 12);
};

pub(crate) fn register_device() -> bool {
    type RegisterDriver =
        unsafe extern "C" fn(*const u8, *const FileOperations, u32, *mut c_void) -> i32;
    let register: RegisterDriver = unsafe { mem::transmute(SYMBOLS.nuttx_register_driver) };
    unsafe { register(DEVICE.as_ptr(), &OPERATIONS, 0o600, ptr::null_mut()) == 0 }
}

pub(crate) fn calling_task() -> usize {
    unsafe { ptr::read_volatile(SYMBOLS.nuttx_running_task as *const usize) }
}

extern "C" fn register_descriptor(_file: *mut c_void, frame: *const u8, len: u32) -> i32 {
    let owner = LOADING_TASK.load(Ordering::Acquire);
    if owner == 0 || calling_task() != owner {
        return -13;
    }
    if frame.is_null() || len != 16 {
        return -22;
    }
    let frame = unsafe { frame.cast::<[u8; 16]>().read() };
    let pointer = u32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]]) as usize;
    if &frame[..4] != b"CBR1" || frame[8..] != [0; 8] || pointer == 0 || pointer % 4 != 0 {
        return -22;
    }
    // The loader establishes the allocation bounds only after it returns.
    // The driver records the word without dereferencing it.
    if CANDIDATE
        .compare_exchange(0, pointer, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return -17;
    }
    16
}

/// Called by the Cube worker after independently verifying the native image.
pub(crate) fn load_verified(path: &[u8], name: &[u8], id: &[u8]) -> Registration {
    let owner = calling_task();
    if owner == 0 {
        return Registration::NotLoaded;
    }
    CANDIDATE.store(0, Ordering::Relaxed);
    LOADING_TASK.store(owner, Ordering::Release);
    type Insmod = unsafe extern "C" fn(*const u8, *const u8) -> *const u8;
    let insmod: Insmod = unsafe { mem::transmute(SYMBOLS.nuttx_insmod) };
    let handle = unsafe { insmod(path.as_ptr(), name.as_ptr()) };
    LOADING_TASK.store(0, Ordering::Release);
    let descriptor = CANDIDATE.swap(0, Ordering::AcqRel);
    if handle.is_null() {
        return Registration::NotLoaded;
    }
    if !handle.cast::<u32>().is_aligned() {
        return Registration::Rejected;
    }
    unsafe {
        let start = handle.add(RESIDENT_TEXT_ADDRESS_OFFSET).cast::<u32>().read() as usize;
        let size = handle.add(RESIDENT_TEXT_SIZE_OFFSET).cast::<u32>().read() as usize;
        read_descriptor(start, size, descriptor, id)
    }
    .map_or(Registration::Rejected, Registration::Accepted)
}
