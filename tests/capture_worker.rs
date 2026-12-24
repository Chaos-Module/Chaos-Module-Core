// SPDX-License-Identifier: Apache-2.0
//! Production recorder with a synchronous worker, virtual clock and seekable file.
#![allow(dead_code)]
use std::cell::RefCell;
use std::io::{Cursor, Write};

#[derive(Default)]
struct State {
    time: u32,
    file: Cursor<Vec<u8>>,
    opens: usize,
    closes: usize,
    seeks: usize,
    delays: Vec<u32>,
    ready_after: Option<usize>,
    frame: usize,
    published: bool,
    fail: bool,
}
thread_local! { static JOB: RefCell<State> = RefCell::default(); }
fn job<T>(f: impl FnOnce(&mut State) -> T) -> T {
    JOB.with(|s| f(&mut s.borrow_mut()))
}
mod generated_symbols {
    pub const FS_O_NOFOLLOW: i32 = 4;
}
mod cube_runtime {
    pub unsafe fn service_owner(o: u32) -> bool {
        o == 1
    }
    pub unsafe fn valid_handler(_: u32, _: usize) -> bool {
        true
    }
}
mod dot {
    pub unsafe fn prepare_still(_: bool) -> Result<bool, i32> {
        Ok(true)
    }
    pub unsafe fn cancel_still() {}
}
mod cube_pages {
    pub fn refresh_owner(_: u32) {}
}
mod io {
    use super::*;
    pub unsafe fn fs_write_all(_: i32, data: &[u8]) -> bool {
        job(|s| s.file.write_all(data).is_ok())
    }
}
mod platform {
    use super::*;
    pub const O_RDONLY: i32 = 1;
    pub const O_WRONLY: i32 = 2;
    pub const O_CREAT: i32 = 8;
    pub unsafe fn motion_milliseconds() -> Option<u32> {
        Some(job(|s| s.time))
    }
    pub fn realtime_seconds() -> Option<u32> {
        Some(1234)
    }
    pub fn fs_open(_: *const u8, flags: i32, _: u32) -> i32 {
        if flags & O_CREAT != 0 {
            3
        } else {
            -2
        }
    }
    pub fn fs_close(_: i32) -> i32 {
        0
    }
    pub mod directory {
        pub fn ensure_directory(_: &[u8]) -> bool {
            true
        }
    }
    pub mod native_modules {
        use super::*;
        pub fn spawn(_: &[u8], f: extern "C" fn(i32, *mut *mut u8) -> i32) -> i32 {
            f(0, std::ptr::null_mut())
        }
        pub fn missing_file(fd: i32) -> bool {
            fd == -2
        }
        pub fn rename_path(_: &[u8], _: &[u8]) -> bool {
            job(|s| s.published = true);
            true
        }
        pub fn unlink_if_present(_: &[u8]) {}
        pub fn delay(us: u32) {
            job(|s| {
                s.delays.push(us);
                if s.ready_after == Some(s.delays.len()) {
                    capture::frame_ready();
                }
                // Simulate four milliseconds of scheduler jitter.
                s.time = s.time.wrapping_add(us / 1000 + 4);
            });
        }
    }
    pub mod framebuffer {
        use super::*;
        pub const FRAME_SIZE: usize = 336 * 480 * 3;
        pub fn power() -> u8 {
            2
        }
        pub fn seek(_: i32, offset: u32) -> bool {
            job(|s| {
                s.seeks += 1;
                s.file.set_position(offset as u64);
            });
            true
        }
        pub struct Framebuffer;
        impl Framebuffer {
            pub fn open() -> Option<Self> {
                job(|s| s.opens += 1);
                Some(Self)
            }
            pub fn snapshot(&self, _: &mut [u8; FRAME_SIZE]) -> bool {
                job(|s| {
                    s.frame += 1;
                    s.time = s.time.wrapping_add(if s.frame == 3 { 90 } else { 10 });
                    !s.fail
                })
            }
            pub fn close(self) -> bool {
                job(|s| s.closes += 1);
                true
            }
        }
    }
}
#[path = "../core/src/cube_development/capture.rs"]
mod capture;
type Sink = unsafe extern "C" fn(*const u8, u32, u32) -> i32;
unsafe extern "C" fn encode(op: u32, _: *const u8, _: u32, sink: Sink) -> i32 {
    if op != 4 {
        return 0;
    }
    let block = [1; 4096];
    if job(|s| s.frame) <= 4 {
        return sink(block.as_ptr(), 4096, u32::MAX);
    }
    capture::run(0, 0, 0);
    if sink(block.as_ptr(), 8, u32::MAX) != 0 {
        return -1;
    }
    // Pending, spanning a flush, and already flushed. Reject past EOF.
    for (at, data) in [(16386, [2, 3]), (16383, [4, 5]), (0, [6, 7])] {
        if sink(data.as_ptr(), 2, at) != 0 {
            return -1;
        }
    }
    if sink(block.as_ptr(), 2, 16391) == 0 {
        return -1;
    }
    sink([9].as_ptr(), 1, u32::MAX)
}

#[test]
fn one_open_per_job_buffered_patches_and_frame_pacing() {
    job(|s| s.time = u32::MAX - 5);
    assert_eq!(capture::register(1, Some(encode)), 0);
    assert_eq!(capture::shortcut(true), 0);
    job(|s| {
        assert!(s.published);
        assert_eq!((s.opens, s.closes, s.frame), (1, 1, 5));
        assert_eq!(s.seeks, 4);
        assert_eq!(&s.delays[..3], &[57000, 53000, 2000]);
        let bytes = s.file.get_ref();
        assert_eq!(&bytes[..2], &[6, 7]);
        assert_eq!(&bytes[16383..], &[4, 5, 1, 2, 3, 1, 1, 1, 1, 9]);
        s.published = false;
        s.fail = true;
    });
    assert_eq!(capture::shortcut(true), 0);
    assert!(!capture::success());
    job(|s| {
        assert!(!s.published);
        assert_eq!((s.opens, s.closes), (2, 2));
        s.delays.clear();
        s.fail = false;
    });
    // No overlay redraw signal. Never save an old framebuffer on timeout.
    assert_eq!(capture::shortcut(false), 0);
    assert_eq!(capture::media_state(1), -5);
    assert_eq!(capture::media_state(1), 0);
    assert!(!capture::success());
    job(|s| {
        assert!(!s.published);
        assert_eq!((s.opens, s.closes), (2, 2));
        assert_eq!(s.delays, vec![10000; 150]);
        s.delays.clear();
        s.ready_after = Some(3);
        s.frame = 0;
    });
    assert_eq!(capture::shortcut(false), 0);
    assert!(capture::success());
    job(|s| {
        assert!(s.published);
        assert_eq!(s.delays, vec![10000; 3]);
        assert_eq!((s.opens, s.closes, s.frame), (3, 3, 1));
    });
}
