// SPDX-License-Identifier: Apache-2.0
// In-memory VFS used by the native P67 storage and transaction suites.
use std::{
    cell::RefCell,
    collections::BTreeMap,
    ffi::{c_void, CStr},
};
#[derive(Default)]
struct Fs {
    files: BTreeMap<Vec<u8>, Vec<u8>>,
    handles: BTreeMap<i32, (Vec<u8>, usize)>,
    clock: std::collections::VecDeque<u32>,
    #[cfg(any(chaos_p65, chaos_n67))]
    reloads: usize,
    fail_rename: bool,
    fail_on: Option<Vec<u8>>,
    interrupt_on: Option<Vec<u8>>,
    short: bool,
    fail_sync: bool,
    fail_reads: usize,
}
thread_local! {static FS:RefCell<Fs>=RefCell::default();}
fn fs<T>(f: impl FnOnce(&mut Fs) -> T) -> T {
    FS.with(|s| f(&mut s.borrow_mut()))
}

mod generated_symbols {
    use super::*;
    pub const FS_O_NOFOLLOW: i32 = 0x1000;
    pub struct Symbols {
        pub user_memalign: unsafe extern "C" fn(u32, u32) -> *mut u8,
        pub user_free: unsafe extern "C" fn(*mut u8),
        pub capture_lseek: unsafe extern "C" fn(i32, i64, u32) -> i64,
        #[cfg(any(chaos_p65, chaos_n67))]
        pub fitness_reload_vigor: unsafe extern "C" fn(),
        pub nuttx_fsync: unsafe extern "C" fn(i32) -> i32,
    }
    unsafe extern "C" fn alloc(_: u32, n: u32) -> *mut u8 {
        extern "C" {
            fn malloc(n: usize) -> *mut c_void;
        }
        malloc(n as usize).cast()
    }
    unsafe extern "C" fn release(p: *mut u8) {
        extern "C" {
            fn free(p: *mut c_void);
        }
        free(p.cast())
    }
    unsafe extern "C" fn seek(fd: i32, pos: i64, w: u32) -> i64 {
        fs(|s| {
            let (p, off) = s.handles.get_mut(&fd).unwrap();
            *off = if w == 2 {
                s.files[p].len()
            } else {
                pos as usize
            };
            *off as i64
        })
    }
    unsafe extern "C" fn sync(_: i32) -> i32 {
        fs(|s| {
            if std::mem::take(&mut s.fail_sync) {
                -1
            } else {
                0
            }
        })
    }
    #[cfg(any(chaos_p65, chaos_n67))]
    unsafe extern "C" fn reload() {
        fs(|s| s.reloads += 1);
    }
    pub const SYMBOLS: Symbols = Symbols {
        user_memalign: alloc,
        user_free: release,
        capture_lseek: seek,
        #[cfg(any(chaos_p65, chaos_n67))]
        fitness_reload_vigor: reload,
        nuttx_fsync: sync,
    };
}
#[path = "../core/src/platform/p67_storage.rs"]
mod p67_storage;
mod platform {
    use super::*;
    pub(crate) use crate::p67_storage;
    pub unsafe fn motion_milliseconds() -> Option<u32> {
        fs(|s| s.clock.pop_front())
    }
    pub const O_RDONLY: i32 = 1;
    pub const O_WRONLY: i32 = 2;
    pub const O_CREAT: i32 = 4;
    pub const O_TRUNC: i32 = 32;
    pub unsafe fn fs_open(p: *const u8, flags: i32, _: i32) -> i32 {
        let key = CStr::from_ptr(p.cast()).to_bytes_with_nul().to_vec();
        assert_ne!(flags & 0x1000, 0);
        fs(|s| {
            if flags & O_CREAT != 0 {
                s.files.entry(key.clone()).or_default();
            }
            let Some(data) = s.files.get_mut(&key) else {
                return -2;
            };
            if flags & O_TRUNC != 0 {
                data.clear();
            }
            let id = (3..).find(|k| !s.handles.contains_key(k)).unwrap();
            s.handles.insert(id, (key, 0));
            id
        })
    }
    pub unsafe fn fs_read(fd: i32, out: *mut c_void, len: u32) -> i32 {
        fs(|s| {
            if s.fail_reads > 0 {
                s.fail_reads -= 1;
                return -5;
            }
            let (path, off) = s.handles.get_mut(&fd).unwrap();
            let bytes = &s.files[path][*off..];
            let n = bytes.len().min(len as usize).min(
                if len == 98 && path.starts_with(b"/data/app/") {
                    98
                } else {
                    59
                },
            );
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out.cast(), n);
            *off += n;
            n as i32
        })
    }
    pub unsafe fn fs_write(fd: i32, src: *const c_void, len: u32) -> i32 {
        fs(|s| {
            let (path, off) = s.handles.get_mut(&fd).unwrap();
            let data = s.files.get_mut(path).unwrap();
            let n = if std::mem::take(&mut s.short) {
                2
            } else {
                len as usize
            };
            data.resize(data.len().max(*off + n), 0);
            std::ptr::copy_nonoverlapping(src.cast(), data[*off..].as_mut_ptr(), n);
            *off += n;
            n as i32
        })
    }
    pub unsafe fn fs_close(fd: i32) -> i32 {
        fs(|s| s.handles.remove(&fd).unwrap());
        0
    }
    #[cfg(any(chaos_p65, chaos_n67))]
    pub mod directory {
        pub fn ensure_directory(path: &[u8]) -> bool {
            path.starts_with(b"/data/fitness") && path.ends_with(&[0])
        }
    }
    pub mod native_modules {
        use super::*;
        pub fn missing_file(n: i32) -> bool {
            n == -2
        }
        pub fn rename_path(a: &[u8], b: &[u8]) -> bool {
            fs(|s| {
                if b == b"history\0" && std::mem::take(&mut s.fail_rename) {
                    return false;
                }
                if s.fail_on.as_deref() == Some(b) {
                    s.fail_on = None;
                    return false;
                }
                if s.interrupt_on.as_deref() == Some(b) {
                    s.interrupt_on = None;
                    panic!("simulated power loss before publication");
                }
                let v = s.files.remove(a).unwrap();
                s.files.insert(b.to_vec(), v);
                true
            })
        }
        pub fn unlink_if_present(p: &[u8]) -> bool {
            fs(|s| s.files.remove(p));
            true
        }
    }
}
mod io {
    pub unsafe fn fs_write_all(fd: i32, b: &[u8]) -> bool {
        super::platform::fs_write(fd, b.as_ptr().cast(), b.len() as u32) == b.len() as i32
    }
}
fn put(p: &[u8], b: &[u8]) {
    fs(|s| s.files.insert(p.to_vec(), b.to_vec()));
}
