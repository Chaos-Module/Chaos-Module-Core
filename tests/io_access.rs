//! Execute production file shims with a permission-checking NuttX boundary.
//! rustc --edition=2021 --test tests/io_access.rs -o /tmp/chaos-io-tests
#![allow(dead_code)]
use core::ffi::c_void;
use std::sync::Mutex;

#[path = "../core/src/io.rs"] mod io;
#[path = "../core/src/generated_symbols.rs"] mod generated_symbols;
#[path = "../core/src/settings_entry.rs"] mod settings_entry;
mod metrics { pub use crate::io::{chaos_fs_read, fs_write_file}; }
mod app {
    pub fn app_id() -> u16 { unreachable!() }
    pub fn registered() -> bool { unreachable!() }
}

#[derive(Default)]
struct File {
    flags: i32, position: usize, bytes: Vec<u8>, closes: usize, fail_read: bool,
}
static FILE: Mutex<File> = Mutex::new(File {
    flags: 0, position: 0, bytes: Vec::new(), closes: 0, fail_read: false,
});

mod platform {
    use super::*;
    pub use crate::generated_symbols::{FS_O_RDONLY as O_RDONLY, FS_O_WRONLY as O_WRONLY,
        FS_O_CREAT as O_CREAT, FS_O_TRUNC as O_TRUNC};
    pub unsafe fn fs_open(path: *const u8, flags: i32, mode: i32) -> i32 {
        assert!(!path.is_null());
        let mut f = FILE.lock().unwrap();
        f.flags = flags;
        f.position = 0;
        if flags & 4 != 0 { assert_eq!(mode, 0o644); }
        if flags & 0x20 != 0 { f.bytes.clear(); }
        7
    }
    pub unsafe fn fs_read(fd: i32, out: *mut c_void, cap: u32) -> i32 {
        assert_eq!(fd, 7);
        let mut f = FILE.lock().unwrap();
        // Exact target checks bit0, so Linux's O_RDONLY=0 fails here.
        if f.flags & 1 == 0 || f.fail_read { return -13; }
        let n = (cap as usize).min(2).min(f.bytes.len() - f.position);
        core::ptr::copy_nonoverlapping(f.bytes.as_ptr().add(f.position), out.cast::<u8>(), n);
        f.position += n;
        n as i32
    }
    pub unsafe fn fs_write(fd: i32, data: *const c_void, len: u32) -> i32 {
        assert_eq!(fd, 7);
        let mut f = FILE.lock().unwrap();
        if f.flags & 2 == 0 { return -13; }
        let n = (len as usize).min(2);
        f.bytes.extend_from_slice(core::slice::from_raw_parts(data.cast::<u8>(), n));
        n as i32
    }
    pub unsafe fn fs_close(fd: i32) -> i32 {
        assert_eq!(fd, 7);
        FILE.lock().unwrap().closes += 1;
        0
    }
    pub unsafe fn lv_event_get_code(_: *mut c_void) -> u32 { unreachable!() }
    pub unsafe fn activity_page_goto(_: u32, _: u32, _: u32, _: u32) -> i32 { unreachable!() }
    pub unsafe fn lv_obj_add_event_cb(_: *mut c_void, _: *const c_void, _: u32, _: *mut c_void) { unreachable!() }
}

#[test]
fn settings_option_and_state_use_target_permissions_and_close_every_file() {
    FILE.lock().unwrap().bytes = vec![1];
    let mut byte = [0; 8];
    unsafe {
        assert!(settings_entry::enabled(), "the real settings gate must observe the saved option");
        assert_eq!(FILE.lock().unwrap().flags, 1);
        assert!(io::fs_write_file(b"/data/chaos/settings.state\0".as_ptr(), b"state"));
        assert_eq!(FILE.lock().unwrap().flags, 0x26);
        assert_eq!(FILE.lock().unwrap().bytes, b"state");
        assert_eq!(io::chaos_fs_read(b"/proc/cpuload\0".as_ptr(), byte.as_mut_ptr(), 8), 5);
        assert_eq!(&byte[..5], b"state");
        FILE.lock().unwrap().fail_read = true;
        assert_eq!(io::chaos_fs_read(b"/proc/cpuload\0".as_ptr(), byte.as_mut_ptr(), 8), -1);
    }
    assert_eq!(FILE.lock().unwrap().closes, 4);
}
