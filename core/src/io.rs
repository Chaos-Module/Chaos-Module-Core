//! File access for modules and settings, through the exact target's IO ABI.
use core::ffi::c_void;
use crate::platform;

/// Read up to cap bytes. Empty files return zero; IO errors return negative.
/// Caller owns path/output buffers; called on the current UI owner thread.
#[no_mangle]
pub unsafe extern "C" fn chaos_fs_read(path: *const u8, out: *mut u8, cap: u32) -> i32 {
    if path.is_null() || out.is_null() || cap == 0 { return -1; }
    let fd = platform::fs_open(path, platform::O_RDONLY, 0);
    if fd < 0 { return -1; }
    let mut total = 0;
    while total < cap {
        let n = platform::fs_read(fd, out.add(total as usize).cast::<c_void>(), cap - total);
        if n < 0 || n as u32 > cap - total {
            platform::fs_close(fd);
            return -1;
        }
        if n == 0 { break; }
        total += n as u32;
    }
    if platform::fs_close(fd) != 0 { return -1; }
    total as i32
}

/// Truncate and write the complete state record, including short writes.
pub unsafe fn fs_write_file(path: *const u8, bytes: &[u8]) -> bool {
    let fd = platform::fs_open(path, platform::O_WRONLY | platform::O_CREAT | platform::O_TRUNC, 0o644);
    if fd < 0 { return false; }
    let wrote = fs_write_all(fd, bytes);
    platform::fs_close(fd) == 0 && wrote
}

/// Write the entire buffer to a caller-owned descriptor.
pub unsafe fn fs_write_all(fd: i32, bytes: &[u8]) -> bool {
    let mut total = 0;
    while total < bytes.len() {
        let n = platform::fs_write(fd, bytes.as_ptr().add(total).cast::<c_void>(), (bytes.len() - total) as u32);
        if n <= 0 || n as usize > bytes.len() - total {
            return false;
        }
        total += n as usize;
    }
    true
}
