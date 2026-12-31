//! The serial worker publishes progress only. The permanent UI timer owns
//! the native session and never changes the configured dimmer preference.
use crate::{generated_symbols::SYMBOLS, platform::p67_proxy::monotonic_ms};
use core::{
    ffi::c_void,
    mem, ptr,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};

static PROGRESS: AtomicU32 = AtomicU32::new(0);
static INITIALIZATION: AtomicBool = AtomicBool::new(false);
// Releasing a keep-on session at the exact instant the last Cube reports
// ready can inherit an already-expired firmware dimmer deadline and blank the
// display immediately. Keep the screen awake for one normal heartbeat window
// after the gate closes, then let the user's configured timeout take over.
const COMPLETION_GRACE_MS: u32 = 15_000;
static COMPLETION_GRACE: AtomicU32 = AtomicU32::new(0);
static mut HANDLE: *mut c_void = ptr::null_mut();

pub(crate) fn begin_initialization() {
    COMPLETION_GRACE.store(0, Ordering::Release);
    INITIALIZATION.store(true, Ordering::Release);
}

pub(crate) fn finish_initialization() {
    INITIALIZATION.store(false, Ordering::Release);
    if let Some(now) = monotonic_ms() {
        COMPLETION_GRACE.store((now as u32).max(1), Ordering::Release);
    }
}

pub(crate) fn publish(progress_ms: Option<u32>) {
    PROGRESS.store(progress_ms.map_or(0, |t| t.max(1)), Ordering::Release);
}

/// Only called on the UI timer thread. The independent deadline also handles
/// a stalled worker or a peer that sends heartbeats but stops writing.
pub(crate) unsafe fn tick() {
    let last = PROGRESS.load(Ordering::Acquire);
    let grace_start = COMPLETION_GRACE.load(Ordering::Acquire);
    let grace_active = grace_start != 0
        && monotonic_ms().is_some_and(|now| {
            (now as u32).max(1).wrapping_sub(grace_start) < COMPLETION_GRACE_MS
        });
    if grace_start != 0 && !grace_active {
        COMPLETION_GRACE.store(0, Ordering::Release);
    }
    if last == 0 && !INITIALIZATION.load(Ordering::Acquire) && !grace_active && HANDLE.is_null() {
        return;
    }
    let active = INITIALIZATION.load(Ordering::Acquire)
        || grace_active
        || (last != 0
            && monotonic_ms().is_some_and(|now| (now as u32).max(1).wrapping_sub(last) < 15_000));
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
        COMPLETION_GRACE.store(0, Ordering::Release);
        let destroy: unsafe extern "C" fn(*mut c_void) =
            mem::transmute(SYMBOLS.screen_session_destroy);
        let handle = HANDLE;
        HANDLE = ptr::null_mut();
        destroy(handle);
    }
}
