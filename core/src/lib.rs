#![no_std]

use core::panic::PanicInfo;

pub mod app;
pub mod generated_symbols;
pub mod homepage;
pub mod platform;
pub mod ui;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

#[no_mangle]
pub extern "C" fn chaos_core_init() {
    let _ = app::register_chaos_app();
}

#[used]
#[link_section = ".init_array"]
static INIT_ARRAY: extern "C" fn() = chaos_core_init;
