//! P67 implementation of the public Cube CBR1 registration endpoint.

use crate::generated_identity::{RESIDENT_TEXT_ADDRESS_OFFSET, RESIDENT_TEXT_SIZE_OFFSET};
use crate::generated_symbols::SYMBOLS;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::{ffi::c_void, mem, ptr, slice};

const DEVICE: &[u8] = b"/dev/cube\0";
const DESCRIPTOR_SIZE: usize = 40;
const DIRECTORY_FLAG: u32 = 1 << 31;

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

#[derive(Clone, Copy)]
pub(crate) enum Registration {
    NotLoaded,
    Rejected,
    Accepted(Resident),
}

/// Lifecycle callbacks from an approved image that remains resident this boot.
#[derive(Clone, Copy)]
pub(crate) struct Resident {
    pub activate: unsafe extern "C" fn(*const c_void) -> i32,
    pub deactivate: unsafe extern "C" fn() -> i32,
    pub title: unsafe extern "C" fn(u32) -> *const u8,
    pub render: unsafe extern "C" fn(u32, *const c_void) -> i32,
    pub event: unsafe extern "C" fn(u32, u32) -> i32,
    pub pages: u32,
    pub directory: bool,
}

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
    unsafe { read_descriptor(handle, descriptor, id) }
        .map_or(Registration::Rejected, Registration::Accepted)
}

unsafe fn read_descriptor(handle: *const u8, descriptor: usize, id: &[u8]) -> Option<Resident> {
    if !handle.cast::<u32>().is_aligned() || descriptor % 4 != 0 {
        return None;
    }
    let start = handle
        .add(RESIDENT_TEXT_ADDRESS_OFFSET)
        .cast::<u32>()
        .read() as usize;
    let size = handle.add(RESIDENT_TEXT_SIZE_OFFSET).cast::<u32>().read() as usize;
    let end = start.checked_add(size)?;
    let contains = |address: usize, count: usize| {
        start != 0 && address >= start && address <= end && count <= end - address
    };
    if !contains(descriptor, DESCRIPTOR_SIZE) {
        return None;
    }
    let words = (descriptor as *const [u32; 10]).read();
    let module_id = words[3] as usize;
    let valid = words[0] as usize == DESCRIPTOR_SIZE
        && words[1] == u32::from_le_bytes(*b"CBA1")
        && words[2] == 1
        && (1..=256).contains(&(words[4] & !DIRECTORY_FLAG))
        && contains(module_id, id.len())
        && slice::from_raw_parts(module_id as *const u8, id.len()) == id
        && words[5..]
            .iter()
            .all(|&address| address & 1 == 1 && contains((address & !1) as usize, 2));
    valid.then(|| Resident {
        activate: mem::transmute(words[5] as usize),
        deactivate: mem::transmute(words[6] as usize),
        title: mem::transmute(words[7] as usize),
        render: mem::transmute(words[8] as usize),
        event: mem::transmute(words[9] as usize),
        pages: words[4] & !DIRECTORY_FLAG,
        directory: words[4] & DIRECTORY_FLAG != 0,
    })
}
