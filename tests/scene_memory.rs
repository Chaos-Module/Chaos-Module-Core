// SPDX-License-Identifier: Apache-2.0
mod ui {
    pub const SCREEN_W: i32 = if cfg!(chaos_p65) { 432 } else { 336 };
    pub const SCREEN_H: i32 = if cfg!(chaos_p65) { 514 } else { 480 };
}
use std::{
    alloc::{alloc_zeroed, dealloc, Layout},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering::*},
};
static BUSY: AtomicBool = AtomicBool::new(false);
static OOM: AtomicBool = AtomicBool::new(false);
static FENCES: AtomicUsize = AtomicUsize::new(0);
static BLOCKS: AtomicUsize = AtomicUsize::new(0);
mod platform {
    pub mod p67_transitions {
        use super::super::*;
        pub unsafe fn frame_fence() -> bool {
            FENCES.fetch_add(1, Relaxed);
            !BUSY.load(Relaxed)
        }
    }
}
mod home {
    pub unsafe fn clean_buf(_: *const u8, _: usize) {}
    pub unsafe fn clean<T>(_: *const T) {}
    pub unsafe fn drop_image(_: u32) {}
}
fn data_range(_: usize, n: usize) -> bool {
    n > 0 && n % 64 == 0
}
struct Symbols {
    user_memalign: unsafe extern "C" fn(u32, u32) -> *mut u32,
    user_free: unsafe extern "C" fn(*mut u32),
}
static SYMBOLS: Symbols = Symbols {
    user_memalign: allocate,
    user_free: free,
};
unsafe extern "C" fn allocate(a: u32, n: u32) -> *mut u32 {
    assert_eq!(a, 64);
    if OOM.load(Relaxed) {
        return std::ptr::null_mut();
    }
    let len = n as usize + 64;
    let p = alloc_zeroed(Layout::from_size_align(len, 64).unwrap());
    p.cast::<usize>().write(len);
    BLOCKS.fetch_add(1, Relaxed);
    p.add(64).cast()
}
unsafe extern "C" fn free(p: *mut u32) {
    let base = p.cast::<u8>().sub(64);
    let bytes = base.cast::<usize>().read();
    dealloc(base, Layout::from_size_align(bytes, 64).unwrap());
    BLOCKS.fetch_sub(1, Relaxed);
}
#[path = "../core/src/platform/p67_display/texture.rs"]
mod texture;
use texture::*;
#[test]
fn failure_keeps_live_pixels_and_retirement_waits_for_gpu() {
    unsafe {
        let mut t = Texture::EMPTY;
        let mut b = Batch::default();
        let handle = t.paint(&mut b, 16, 16, false, |p| p.fill(23)).unwrap();
        assert_eq!(FENCES.load(Relaxed), 0);
        BUSY.store(true, Relaxed);
        assert!(t.paint(&mut b, 16, 16, false, |_| panic!()).is_none());
        assert!(!t.retire(&mut b));
        assert_eq!(FENCES.load(Relaxed), 1);
        assert_eq!(BLOCKS.load(Relaxed), 1);
        BUSY.store(false, Relaxed);
        OOM.store(true, Relaxed);
        let mut next = Batch::default();
        assert!(t.paint(&mut next, 32, 32, true, |_| panic!()).is_none());
        assert!(t.read::<256>().unwrap().iter().all(|&v| v == 23));
        OOM.store(false, Relaxed);
        assert_eq!(
            t.paint(&mut next, 32, 32, true, |p| p.fill(55)),
            Some(handle)
        );
        assert_eq!(BLOCKS.load(Relaxed), 1);
        assert_eq!(t.read::<1024>().unwrap()[1023], 55);
        assert!(t.retire(&mut next) && t.retire(&mut next));
        assert_eq!(FENCES.load(Relaxed), 2);
        assert_eq!(BLOCKS.load(Relaxed), 0);
    }
}
