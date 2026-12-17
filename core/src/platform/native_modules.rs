//! Native module and task ABI of the selected firmware. The caller owns the
//! verified file and never removes a resident native module.

use crate::generated_symbols::SYMBOLS;
#[cfg(feature = "p2-probe")]
use crate::generated_identity::{RESIDENT_TEXT_ADDRESS_OFFSET, RESIDENT_TEXT_SIZE_OFFSET};
#[cfg(feature = "p2-probe")]
use chaos_sdk::{Header, ModuleDescriptor};
use core::{ffi::c_void, mem, ptr};

// The native initializer, not Rust, owns this opaque buffer. The original
// P67 uses five words. The newer scheduler writes and copies seven words.
#[repr(C)]
struct TaskOptions([u32; 7]);

pub(crate) type Entry = extern "C" fn(i32, *mut *mut u8) -> i32;

pub(crate) fn delay(microseconds: u32) {
    type Sleep = unsafe extern "C" fn(u32) -> i32;
    let sleep: Sleep = unsafe { mem::transmute(SYMBOLS.nuttx_usleep) };
    unsafe { sleep(microseconds) };
}

pub(crate) fn unlink_if_present(path: &[u8]) -> bool {
    type Unlink = unsafe extern "C" fn(*const u8) -> i32;
    type Errno = unsafe extern "C" fn() -> *const i32;
    let unlink: Unlink = unsafe { mem::transmute(SYMBOLS.nuttx_unlink) };
    let errno: Errno = unsafe { mem::transmute(SYMBOLS.nuttx_errno_location) };
    unsafe { unlink(path.as_ptr()) == 0 || errno().read() == 2 }
}

pub(crate) fn missing_file(result:i32)->bool {
    let errno:unsafe extern "C" fn()->*const i32=unsafe {mem::transmute(SYMBOLS.nuttx_errno_location)};
    result == -2 || (result == -1 && unsafe {errno().read()} == 2)
}

pub(crate) fn rename_path(source: &[u8], destination: &[u8]) -> bool {
    type Rename = unsafe extern "C" fn(*const u8, *const u8) -> i32;
    let rename: Rename = unsafe { mem::transmute(SYMBOLS.nuttx_rename) };
    unsafe { rename(source.as_ptr(), destination.as_ptr()) == 0 }
}

pub(crate) unsafe fn spawn(name: &'static [u8], entry: Entry) -> i32 {
    spawn_with_stack(name, entry, 8192)
}

pub(crate) unsafe fn spawn_with_stack(name: &'static [u8], entry: Entry, stack_bytes: u32) -> i32 {
    type Init = unsafe extern "C" fn(*mut TaskOptions) -> i32;
    type SetStack = unsafe extern "C" fn(*mut TaskOptions, u32) -> i32;
    type Spawn = unsafe extern "C" fn(
        *const u8,
        Entry,
        *const c_void,
        *const TaskOptions,
        *const c_void,
        *const c_void,
    ) -> i32;
    let init: Init = mem::transmute(SYMBOLS.nuttx_spawnattr_init);
    let set_stack: SetStack = mem::transmute(SYMBOLS.nuttx_spawnattr_setstacksize);
    let spawn: Spawn = mem::transmute(SYMBOLS.nuttx_task_spawn);
    let mut options = TaskOptions([0; 7]);
    let status = init(&mut options);
    if status != 0 {
        return -status.saturating_abs();
    }
    let status = set_stack(&mut options, stack_bytes);
    if status != 0 {
        return -status.saturating_abs();
    }
    spawn(
        name.as_ptr(),
        entry,
        ptr::null(),
        &options,
        ptr::null(),
        ptr::null(),
    )
}

/// The selected target has returned a new resident record whose executable
/// allocation begins with the descriptor. Both callback words must point to
/// Thumb code inside that allocation before the SDK reads them as pointers.
#[cfg(feature = "p2-probe")]
pub(crate) enum LoadError {
    Failed,
    BadDescriptor,
}

#[cfg(feature = "p2-probe")]
pub(crate) unsafe fn load(
    path: &[u8],
    name: &'static [u8],
) -> Result<*const ModuleDescriptor, LoadError> {
    type Insmod = unsafe extern "C" fn(*const u8, *const u8) -> *const u8;
    let insmod: Insmod = mem::transmute(SYMBOLS.nuttx_insmod);
    let handle = insmod(path.as_ptr(), name.as_ptr());
    if handle.is_null() {
        return Err(LoadError::Failed);
    }
    if !handle.cast::<u32>().is_aligned() {
        return Err(LoadError::BadDescriptor);
    }
    let start = handle
        .add(RESIDENT_TEXT_ADDRESS_OFFSET)
        .cast::<u32>()
        .read() as usize;
    let size = handle.add(RESIDENT_TEXT_SIZE_OFFSET).cast::<u32>().read() as usize;
    let descriptor_size = mem::size_of::<ModuleDescriptor>();
    if start == 0 || start % mem::align_of::<ModuleDescriptor>() != 0 || size <= descriptor_size {
        return Err(LoadError::BadDescriptor);
    }
    let end = start.checked_add(size).ok_or(LoadError::BadDescriptor)?;
    if !(start as *const Header)
        .read()
        .accepts::<ModuleDescriptor>()
    {
        return Err(LoadError::BadDescriptor);
    }
    for offset in [
        mem::offset_of!(ModuleDescriptor, activate),
        mem::offset_of!(ModuleDescriptor, deactivate),
    ] {
        let callback = ((start + offset) as *const u32).read() as usize;
        let address = callback & !1;
        if callback & 1 == 0 || address < start + descriptor_size || address >= end {
            return Err(LoadError::BadDescriptor);
        }
    }
    Ok(start as *const ModuleDescriptor)
}
