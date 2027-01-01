//! P67 .043 NuttX file operations. Register only fixed, local endpoints.
use super::SYMBOLS;
use core::{ffi::c_void, mem, ptr};

#[repr(C)]
pub(super) struct FileOperations {
    pub open: Option<extern "C" fn(*mut c_void) -> i32>,
    pub close: Option<extern "C" fn(*mut c_void) -> i32>,
    pub read: Option<extern "C" fn(*mut c_void, *mut u8, u32) -> i32>,
    pub write: extern "C" fn(*mut c_void, *const u8, u32) -> i32,
    pub unused: [usize; 8],
}

#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(mem::size_of::<FileOperations>() == 48);
    assert!(mem::offset_of!(FileOperations, write) == 12);
};

/// The operations live in resident Core memory, even after the provider stops.
pub(super) fn register(path: &'static [u8], ops: &'static FileOperations) -> bool {
    if path.last() != Some(&0) || !path.starts_with(b"/dev/") {
        return false;
    }
    type RegisterDriver =
        unsafe extern "C" fn(*const u8, *const FileOperations, u32, *mut c_void) -> i32;
    #[cfg(chaos_n67)]
    let address = SYMBOLS.register_driver;
    #[cfg(not(chaos_n67))]
    let address = SYMBOLS.nuttx_register_driver;
    let register: RegisterDriver = unsafe { mem::transmute(address) };
    unsafe { register(path.as_ptr(), ops, 0o600, ptr::null_mut()) == 0 }
}
