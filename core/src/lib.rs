#![no_std]

use core::panic::PanicInfo;

pub mod generated_symbols;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

#[no_mangle]
pub extern "C" fn chaos_core_init() {
    // Entry point invoked via .init_array on insmod
}

#[used]
#[link_section = ".init_array"]
static INIT_ARRAY: extern "C" fn() = chaos_core_init;
