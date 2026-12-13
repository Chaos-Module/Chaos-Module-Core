//! Single-page Core for the manual ET_REL bring-up target. No background services.
#![no_std]
#![allow(dead_code)]
use core::{ffi::c_void, ptr};
mod app;
#[path = "platform/identity.rs"]
mod identity;
mod mem;
mod generated_identity {
    include!(concat!(env!("CHAOS_BINDINGS_DIR"), "/identity.rs"));
}
mod generated_symbols {
    include!(concat!(env!("CHAOS_BINDINGS_DIR"), "/manual.rs"));
}
#[path = "platform/manual.rs"]
mod platform;

mod homepage {
    use super::*;
    pub unsafe fn mount(root: *mut c_void) {
        let backend = chaos_ui::IdentityBackend {
            image: platform::image,
            text: platform::text,
            align: platform::align,
        };
        chaos_ui::rw6_core_home(
            &backend,
            root,
            concat!(env!("CHAOS_ASSET_DIR"), "/home_header.bin\0").as_bytes(),
            b"Chaos\0",
            ["CPU占用 67%\0".as_bytes(), "内存占用 91M/78M\0".as_bytes(), "存储占用 91M/78M\0".as_bytes()],
            "工具\0".as_bytes(),
            ["系统美化\0".as_bytes(), "应用管理\0".as_bytes(), "更多\0".as_bytes()],
        );
    }
}

extern "C" fn register_on_ui_thread(timer: *mut c_void) {
    if timer.is_null() {
        return;
    }
    unsafe { platform::delete_timer(timer) };
    let status: &[u8] = match app::register() {
        0 => b"registered\n",
        -2 => b"app_ids_occupied\n",
        -3 => b"page_rejected\n",
        _ => b"registration_rejected\n",
    };
    unsafe { platform::report(status) };
}

/// NuttX ET_REL calls e_entry(module_info) and uses its signed result.
/// A negative return must never leave a callback in the scheduler.
#[no_mangle]
pub extern "C" fn chaos_core_init(info: *mut c_void) -> i32 {
    if info.is_null() || !identity::boot_target_matches() {
        return -19;
    }
    unsafe {
        if !platform::report(b"waiting_ui\n") {
            return -5;
        }
        if platform::schedule(register_on_ui_thread, 100, ptr::null_mut()).is_null() {
            platform::report(b"timer_unavailable\n");
            return -12;
        }
    }
    0
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop()
    }
}
