//! Validate the public Cube activation descriptor after target-specific loading.

use core::{ffi::c_void, mem, slice};

const DESCRIPTOR_SIZE: usize = 40;
const DIRECTORY_FLAG: u32 = 1 << 31;

pub(crate) fn calling_task() -> usize {
    use crate::generated_symbols::SYMBOLS;
    unsafe { core::ptr::read_volatile(SYMBOLS.nuttx_running_task as *const usize) }
}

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

/// `start..start + size` must be a live, readable native allocation.
/// The loader must keep it resident and publish code before calling a callback.
pub(crate) unsafe fn read_descriptor(
    start: usize,
    size: usize,
    descriptor: usize,
    id: &[u8],
) -> Option<Resident> {
    let end = start.checked_add(size)?;
    let contains = |address: usize, count: usize| {
        start != 0 && address >= start && address <= end && count <= end - address
    };
    if descriptor % 4 != 0 || !contains(descriptor, DESCRIPTOR_SIZE) {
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
