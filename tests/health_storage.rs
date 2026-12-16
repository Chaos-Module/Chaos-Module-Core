// SPDX-License-Identifier: Apache-2.0
//! Run the target's actual storage and rollback code on a private in-memory VFS.
#![allow(dead_code, unnecessary_transmutes)]
#[path = "../core/src/platform/p67_health/codec.rs"]
mod codec;
#[path = "../core/src/platform/p67_health/storage.rs"]
mod storage;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    ffi::{c_void, CStr},
};
use storage::{load, matches, pair, patch, View};
#[derive(Default)]
struct Fs {
    files: BTreeMap<Vec<u8>, Vec<u8>>,
    handles: BTreeMap<i32, (Vec<u8>, usize)>,
    fail_rename: bool,
    short: bool,
    fail_sync: bool,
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
    pub const SYMBOLS: Symbols = Symbols {
        user_memalign: alloc,
        user_free: release,
        capture_lseek: seek,
        nuttx_fsync: sync,
    };
}
#[path = "../core/src/platform/p67_storage.rs"]
mod p67_storage;
mod platform {
    pub(crate) use crate::p67_storage;
    use super::*;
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
            let (path, off) = s.handles.get_mut(&fd).unwrap();
            let bytes = &s.files[path][*off..];
            let n = bytes.len().min(len as usize).min(59);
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
fn write_pair(original: &[u8], clock: impl Fn() -> bool) -> Result<(), i32> {
    pair(
        View {
            path: b"detail\0",
            temp: b"d.tmp\0",
            original,
            next: b"new details",
        },
        View {
            path: b"history\0",
            temp: b"h.tmp\0",
            original: b"old",
            next: b"new history",
        },
        clock,
    )
}
fn clean() {
    fs(|s| {
        assert!(s.handles.is_empty());
        assert!(!s.files.keys().any(|p| p.ends_with(b".tmp\0")));
    })
}
#[test]
fn second_rename_failure_restores_or_removes_first() {
    put(b"history\0", b"old");
    for original in [&b""[..], b"old details"] {
        if !original.is_empty() {
            put(b"detail\0", original);
        }
        fs(|s| s.fail_rename = true);
        assert!(write_pair(original, || true).is_err());
        assert_eq!(&*load(b"detail\0", 48, true).unwrap(), original);
        matches(b"history\0", b"old").unwrap();
        clean();
    }
}
#[test]
fn cannot_publish_across_midnight_on_sync_failure_or_over_newer_record() {
    use std::cell::Cell;
    put(b"history\0", b"old");
    let allowed = Cell::new(true);
    assert_eq!(
        write_pair(&[], || allowed.replace(false)),
        Err(codec::STALE)
    );
    fs(|s| s.fail_sync = true);
    assert!(write_pair(&[], || true).is_err());
    put(b"detail\0", b"other");
    assert!(write_pair(&[], || true).is_err());
    matches(b"history\0", b"old").unwrap();
    matches(b"detail\0", b"other").unwrap();
    write_pair(b"other", || true).unwrap();
    matches(b"history\0", b"new history").unwrap();
    matches(b"detail\0", b"new details").unwrap();
    clean();
}
#[test]
fn repair_partial_write_while_refusing_to_revert_external_changes() {
    let name = b"db\0";
    let original = [32u8; 388];
    put(name, &original);
    assert!(load(name, 387, false).is_err());
    let mut expected = load(name, 388, false).unwrap();
    fs(|s| s.short = true);
    assert!(patch(name, &mut expected, 76, 0x789abcde).is_err());
    matches(name, &expected).unwrap();
    patch(name, &mut expected, 76, 0x20202020).unwrap();
    matches(name, &original).unwrap();
    put(name, &[35u8; 388]);
    assert_eq!(patch(name, &mut expected, 76, 2), Err(codec::STALE));
    matches(name, &[35u8; 388]).unwrap();
    clean();
}

#[test]
fn summary_updates_do_not_create_or_replace_a_timeline() {
    let publish = |original: &[u8], clock: &dyn Fn() -> bool| {
        pair(
            View {
                path: b"detail\0",
                temp: b"d.tmp\0",
                original,
                next: original,
            },
            View {
                path: b"history\0",
                temp: b"h.tmp\0",
                original: b"old",
                next: b"after",
            },
            clock,
        )
    };
    put(b"history\0", b"old");
    let at = std::cell::Cell::new(0);
    assert_eq!(
        publish(&[], &|| {
            at.set(at.get() + 1);
            at.get() < 3
        }),
        Err(codec::STALE)
    );
    matches(b"history\0", b"old").unwrap();
    matches(b"detail\0", &[]).unwrap();
    put(b"detail\0", b"untouched");
    assert_eq!(publish(&[], &|| true), Err(codec::STALE));
    publish(b"untouched", &|| true).unwrap();
    matches(b"history\0", b"after").unwrap();
    matches(b"detail\0", b"untouched").unwrap();
    clean();
}

#[test]
fn single_history_checks_newer_writes_and_rolls_back_after_publish() {
    use std::cell::Cell;
    let name = b"history\0";
    let publish = |original: &[u8], ready: &dyn Fn() -> Result<(), i32>| {
        storage::single(
            View {
                path: name,
                temp: b"h.tmp\0",
                original,
                next: b"new",
            },
            ready,
        )
    };
    for original in [&b""[..], b"old"] {
        if !original.is_empty() {
            put(name, original);
        }
        for action in [0, 1, 2] {
            fs(|s| {
                s.fail_sync = action == 0;
                s.fail_rename = action == 1;
            });
            let before = Cell::new(true);
            assert_eq!(
                publish(original, &|| if before.replace(false) {
                    Ok(())
                } else {
                    Err(-16)
                }),
                Err(if action == 2 { -16 } else { -5 })
            );
            matches(name, original).unwrap();
            clean();
        }
    }
    let before = Cell::new(true);
    assert_eq!(
        publish(b"old", &|| {
            if before.replace(false) {
                return Ok(());
            }
            put(name, b"external");
            Err(codec::STALE)
        }),
        Err(-117)
    );
    matches(name, b"external").unwrap();
    assert_eq!(publish(b"old", &|| Ok(())), Err(codec::STALE));
    publish(b"external", &|| Ok(())).unwrap();
    matches(name, b"new").unwrap();
    clean();
}
