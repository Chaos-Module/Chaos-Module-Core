#![no_std]

//! Chaos Core — minimal runtime for the p67-3.101.043 target.
//!
//! Phase 1 scope: register the native `Chaos` application, own its page
//! lifecycle, and render the homepage from design-exported images. Dynamic
//! business modules are a later phase; nothing here assumes how they will be
//! loaded, so a loader backend can be added without restructuring this crate.

use core::panic::PanicInfo;

pub mod app;
pub mod generated_symbols;
pub mod homepage;
pub mod platform;
pub mod ui;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    // A panic inside a loaded module cannot unwind into the firmware: the only
    // safe response is to stop this thread's work and leave the UI thread alone.
    loop {}
}

/// Entry point run by NuttX `insmod` through the `.init_array` section.
#[no_mangle]
pub extern "C" fn chaos_core_init() {
    let _ = app::register();
}

#[used]
#[link_section = ".init_array"]
static INIT_ARRAY: extern "C" fn() = chaos_core_init;
