//! The serial worker publishes progress only. The permanent UI timer owns
//! the native session and never changes the configured dimmer preference.
use crate::{generated_symbols::SYMBOLS, platform::p67_proxy::monotonic_ms};
use core::{ffi::c_void, mem, ptr, sync::atomic::{AtomicU32, Ordering}};

static PROGRESS: AtomicU32 = AtomicU32::new(0);
static mut HANDLE: *mut c_void = ptr::null_mut();

pub(crate) fn publish(progress_ms: Option<u32>) {
    PROGRESS.store(progress_ms.map_or(0, |t| t.max(1)), Ordering::Release);
}

/// Only called on the UI timer thread. The independent deadline also handles
/// a stalled worker or a peer that sends heartbeats but stops writing.
pub(crate) unsafe fn tick() {
    let last = PROGRESS.load(Ordering::Acquire);
    if last == 0 && HANDLE.is_null() {
        return;
    }
    let active = last != 0 && monotonic_ms().is_some_and(|now| {
        (now as u32).max(1).wrapping_sub(last) < 15_000
    });
    if active && HANDLE.is_null() {
        let create: unsafe extern "C" fn(*const u8) -> *mut c_void =
            mem::transmute(SYMBOLS.screen_session_create);
        let handle = create(b"ChaosConnect.Cube\0".as_ptr());
        if !handle.is_null() {
            let keep: unsafe extern "C" fn(*mut c_void, u32) =
                mem::transmute(SYMBOLS.screen_session_set_keepon);
            let start: unsafe extern "C" fn(*mut c_void, u32) =
                mem::transmute(SYMBOLS.screen_session_start);
            HANDLE = handle;
            keep(handle, 1);
            start(handle, 0);
        }
    } else if !active && !HANDLE.is_null() {
        let destroy: unsafe extern "C" fn(*mut c_void) =
            mem::transmute(SYMBOLS.screen_session_destroy);
        let handle = HANDLE;
        HANDLE = ptr::null_mut();
        destroy(handle);
    }
}
