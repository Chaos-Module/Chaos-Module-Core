// SPDX-License-Identifier: Apache-2.0
//! Standalone ARM test entry. Compile after the N67 release build.
#![no_std]
#![no_main]
#![allow(dead_code)]
#[path = "../build/n67-3.1.190/bindings/symbols.rs"]
mod generated_symbols;
#[path = "../core/src/platform/terminal.rs"]
mod pty;
#[path = "../core/src/terminal.rs"]
mod terminal;
mod platform {
    use super::generated_symbols::SYMBOLS;
    pub(crate) use super::pty as terminal;
    use core::{ffi::c_void, mem::transmute};
    pub unsafe fn fs_open(p: *const u8, f: i32, m: i32) -> i32 {
        transmute::<usize, unsafe extern "C" fn(*const u8, i32, i32) -> i32>(SYMBOLS.nuttx_open)(
            p, f, m,
        )
    }
    pub unsafe fn fs_close(fd: i32) -> i32 {
        transmute::<usize, unsafe extern "C" fn(i32) -> i32>(SYMBOLS.nuttx_close)(fd)
    }
    pub unsafe fn fs_read(fd: i32, p: *mut c_void, n: u32) -> i32 {
        transmute::<usize, unsafe extern "C" fn(i32, *mut c_void, u32) -> i32>(SYMBOLS.nuttx_read)(
            fd, p, n,
        )
    }
    pub unsafe fn fs_write(fd: i32, p: *const c_void, n: u32) -> i32 {
        transmute::<usize, unsafe extern "C" fn(i32, *const c_void, u32) -> i32>(
            SYMBOLS.nuttx_write,
        )(fd, p, n)
    }
    pub mod native_modules {
        pub fn delay(us: u32) {
            unsafe {
                core::mem::transmute::<usize, unsafe extern "C" fn(u32)>(
                    super::SYMBOLS.nuttx_usleep,
                )(us)
            }
        }
    }
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
#[no_mangle]
pub unsafe extern "C" fn command(op: u32, owner: u32, buf: *mut u8, n: usize) -> i32 {
    match op {
        0 => terminal::start(owner),
        1 => terminal::write(owner, core::slice::from_raw_parts(buf, n)),
        2 => terminal::read(owner, core::slice::from_raw_parts_mut(buf, n)),
        _ => terminal::close(owner),
    }
}
