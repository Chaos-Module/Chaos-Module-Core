#![no_std]

//! Chaos Core — minimal runtime for the p67-3.101.043 target.
//!
//! Phase 1 scope: register the native `Chaos` application, own its page
//! lifecycle, and render the homepage from design-exported images. Dynamic
//! business modules are a later phase; nothing here assumes how they will be
//! loaded, so a loader backend can be added without restructuring this crate.

use core::ffi::c_void;
use core::panic::PanicInfo;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};

pub mod app;
pub mod generated_symbols;
pub mod homepage;
pub mod mem;
pub mod metrics;
pub mod platform;
pub mod ui;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    // A panic inside a loaded module cannot unwind into the firmware: the only
    // safe response is to stop this thread's work and leave the UI thread alone.
    loop {}
}

static RETRY_TIMER: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

/// Registration touches the app registry and the launcher list. `insmod` runs
/// init on the module loader's thread, which is not guaranteed to be the
/// registry owner, so a failed attempt is retried once from an LVGL timer —
/// timers fire on the UI thread.
extern "C" fn retry_register(timer: *mut c_void) {
    if !timer.is_null() {
        unsafe { platform::lv_timer_del(timer) };
    }
    RETRY_TIMER.store(ptr::null_mut(), Ordering::Release);
    let _ = app::register();
}

/// Entry point run by NuttX `insmod` through the `.init_array` section.
#[no_mangle]
pub extern "C" fn chaos_core_init() {
    chaos_module_resource_monitor::chaos_module_init();
    if app::register() == 0 {
        return;
    }
    unsafe {
        let timer = platform::lv_timer_create(retry_register, 50, ptr::null_mut());
        if timer.is_null() {
            // No timer available: the direct attempt above is all we get.
            return;
        }
        RETRY_TIMER.store(timer, Ordering::Release);
    }
}

#[used]
#[link_section = ".init_array"]
static INIT_ARRAY: extern "C" fn() = chaos_core_init;
