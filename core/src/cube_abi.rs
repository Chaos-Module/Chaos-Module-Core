//! Validate the public Cube activation descriptor after target-specific loading.

use chaos_sdk::cube::RESOURCE_SAMPLER_FLAG;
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
    pub pages: Option<Pages>,
    pub resource_sampler: bool,
    start: usize,
    end: usize,
    writable: (usize, usize),
}

#[derive(Clone, Copy)]
pub(crate) struct Pages {
    pub count: u32,
    pub directory: bool,
    pub title: unsafe extern "C" fn(u32) -> *const u8,
    pub render: unsafe extern "C" fn(u32, *const c_void) -> i32,
    pub event: unsafe extern "C" fn(u32, u32) -> i32,
}

impl Resident {
    pub fn contains_data(self,address:usize,length:usize)->bool {
        address>=self.start && address<=self.end && length<=self.end-address
    }

    /// The loader owns two disjoint allocations. Executable addresses and
    /// immutable registration records never gain write access.
    pub(crate) fn with_writable(mut self, base: usize, length: usize) -> Option<Self> {
        if length == 0 { return Some(self); }
        let limit = base.checked_add(length)?;
        if base == 0 || base % 4 != 0 || (base < self.end && limit > self.start) {
            return None;
        }
        self.writable = (base, limit);
        Some(self)
    }

    /// N67 materializes a Cube's code and data into one flat allocation.
    /// Its Cube data is writable in place, so scoped requests inside that
    /// allocation share the image's range rather than a second allocation.
    pub(crate) fn with_flat_writable(mut self) -> Option<Self> {
        if self.start == 0 || self.start % 4 != 0 || self.end <= self.start {
            return None;
        }
        self.writable = (self.start, self.end);
        Some(self)
    }

    pub(crate) fn contains_writable(self, address: usize, length: usize) -> bool {
        let (start, end) = self.writable;
        start != 0 && length != 0 && address >= start && address < end && length <= end - address
    }

    pub fn contains_callback(self, address: usize) -> bool {
        let code = address & !1;
        address & 1 != 0 && code >= self.start && code < self.end && self.end - code >= 2
    }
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
    let page_count = words[4] & !(DIRECTORY_FLAG | RESOURCE_SAMPLER_FLAG);
    let directory = words[4] & DIRECTORY_FLAG != 0;
    let resource_sampler = words[4] & RESOURCE_SAMPLER_FLAG != 0;
    let callback = |&address: &u32| address & 1 == 1 && contains((address & !1) as usize, 2);
    let pages = if page_count == 0 {
        if !resource_sampler || directory || words[7..] != [0; 3] {
            return None;
        }
        None
    } else {
        if page_count > 256 || !words[7..].iter().all(callback) {
            return None;
        }
        Some(Pages {
            count: page_count,
            directory,
            title: mem::transmute(words[7] as usize),
            render: mem::transmute(words[8] as usize),
            event: mem::transmute(words[9] as usize),
        })
    };
    let valid = words[0] as usize == DESCRIPTOR_SIZE
        && words[1] == u32::from_le_bytes(*b"CBA1")
        && words[2] == 1
        && contains(module_id, id.len())
        && slice::from_raw_parts(module_id as *const u8, id.len()) == id
        && words[5..7].iter().all(callback);
    valid.then(|| Resident {
        activate: mem::transmute(words[5] as usize),
        deactivate: mem::transmute(words[6] as usize),
        pages,
        resource_sampler,
        start,
        end,
        writable: (0, 0),
    })
}
