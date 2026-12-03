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

static REGISTER_TIMER: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

/// Register from an LVGL timer, never from `insmod`'s init thread.
///
/// `app_install` allocates and splices into the app registry, and `app_lookup`
/// walks it. The old supervisor's notes are blunt about this: registration has
/// to run on the UI thread, and doing it from a write/init context corrupts the
/// heap badly enough to take the system down on the next watchface switch.
/// `insmod` runs init on the module loader thread, which is exactly the wrong
/// place — hence the timer.
extern "C" fn register_on_ui_thread(timer: *mut c_void) {
    if !timer.is_null() {
        unsafe { platform::lv_timer_del(timer) };
    }
    REGISTER_TIMER.store(ptr::null_mut(), Ordering::Release);
    let _ = app::register();
}

/// Entry point run by NuttX `insmod` through the `.init_array` section.
///
/// Deliberately does nothing but schedule work. Touching the registry here is
/// what crashed the first on-device attempt.
#[no_mangle]
pub extern "C" fn chaos_core_init() {
    chaos_module_resource_monitor::chaos_module_init();
    unsafe {
        let timer = platform::lv_timer_create(register_on_ui_thread, 50, ptr::null_mut());
        REGISTER_TIMER.store(timer, Ordering::Release);
    }
}

#[used]
#[link_section = ".init_array"]
static INIT_ARRAY: extern "C" fn() = chaos_core_init;
