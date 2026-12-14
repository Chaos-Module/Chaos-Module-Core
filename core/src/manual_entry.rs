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
    static TITLE: &[u8] = b"Chaos\0";
    static CPU: &[u8] = "CPU 占用\0".as_bytes();
    static MEMORY: &[u8] = "内存占用\0".as_bytes();
    static STORAGE: &[u8] = "存储占用\0".as_bytes();
    static TOOLS: &[u8] = "工具\0".as_bytes();
    static BEAUTIFY: &[u8] = "系统美化\0".as_bytes();
    static APPS: &[u8] = "应用管理\0".as_bytes();
    static MORE: &[u8] = "更多\0".as_bytes();
    unsafe extern "C" fn noop(_: *mut c_void) {}
    pub unsafe fn mount(root: *mut c_void) {
        let surface = chaos_ui::page_surface(&platform::UI, root);
        if surface.is_null() {
            return;
        }
        let content = chaos_ui::page_content(&platform::UI, surface);
        if content.is_null() {
            return;
        }
        platform::configure_scroll(content);
        let back = (platform::IMAGES.create)(
            surface,
            concat!(env!("CHAOS_ASSET_DIR"), "/nav_back.bin\0")
                .as_ptr()
                .cast(),
        );
        if !back.is_null() {
            platform::align(back, chaos_ui::ALIGN_TOP_LEFT, 33, 26);
            platform::click(back, noop);
        }
        let more = (platform::IMAGES.create)(
            surface,
            concat!(env!("CHAOS_ASSET_DIR"), "/keyboard_more.bin\0")
                .as_ptr()
                .cast(),
        );
        if !more.is_null() {
            platform::align(more, chaos_ui::ALIGN_TOP_LEFT, 327, 26);
            platform::click(more, noop);
        }
        let clock = platform::local_time();
        chaos_ui::label(
            &platform::UI,
            surface,
            chaos_ui::LabelSpec {
                text: &clock,
                size: 24,
                color: chaos_ui::THEME.text_faint,
                x: 0,
                y: 14,
                centered: true,
            },
        );
        chaos_ui::label(
            &platform::UI,
            surface,
            chaos_ui::LabelSpec {
                text: TITLE,
                size: 32,
                color: chaos_ui::THEME.text,
                x: 0,
                y: 47,
                centered: true,
            },
        );
        chaos_ui::watch::metric_card(&platform::UI, content, 0, CPU, false);
        chaos_ui::watch::metric_card(&platform::UI, content, 124, MEMORY, true);
        chaos_ui::watch::metric_card(&platform::UI, content, 261, STORAGE, true);
        chaos_ui::section_heading(&platform::UI, content, 396, TOOLS);
        chaos_ui::action_card(&platform::UI, content, 459, BEAUTIFY, Some(noop));
        chaos_ui::action_card(&platform::UI, content, 573, APPS, Some(noop));
        chaos_ui::action_card(&platform::UI, content, 687, MORE, Some(noop));
        chaos_ui::list_spacer(&platform::UI, content, 801, 82);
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
