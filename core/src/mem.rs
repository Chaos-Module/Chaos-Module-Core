//! Compiler-generated memory intrinsics for a `no_std` module.
//!
//! `no_std` has no libc, but rustc still emits calls to `memcmp`, `__aeabi_memclr*`
//! and friends for slice comparisons and zero-initialised locals. Those have to
//! exist somewhere in the final object or `insmod` refuses the module for
//! undefined symbols.
//!
//! The loops use volatile accesses on purpose: a plain loop gets recognised and
//! rewritten back into a call to the very symbol being defined, which recurses
//! forever on device.

#![allow(non_snake_case)]

use core::ptr;

#[no_mangle]
pub unsafe extern "C" fn memcmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    let mut i = 0usize;
    while i < n {
        let x = ptr::read_volatile(a.add(i));
        let y = ptr::read_volatile(b.add(i));
        if x != y {
            return x as i32 - y as i32;
        }
        i += 1;
    }
    0
}

#[no_mangle]
pub unsafe extern "C" fn memcpy(dest: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    let mut i = 0usize;
    while i < n {
        let v = ptr::read_volatile(src.add(i));
        ptr::write_volatile(dest.add(i), v);
        i += 1;
    }
    dest
}

#[no_mangle]
pub unsafe extern "C" fn memmove(dest: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    if (dest as usize) <= (src as usize) {
        let mut i = 0usize;
        while i < n {
            let v = ptr::read_volatile(src.add(i));
            ptr::write_volatile(dest.add(i), v);
            i += 1;
        }
    } else {
        let mut i = n;
        while i > 0 {
            i -= 1;
            let v = ptr::read_volatile(src.add(i));
            ptr::write_volatile(dest.add(i), v);
        }
    }
    dest
}

#[no_mangle]
pub unsafe extern "C" fn memset(dest: *mut u8, value: i32, n: usize) -> *mut u8 {
    let byte = value as u8;
    let mut i = 0usize;
    while i < n {
        ptr::write_volatile(dest.add(i), byte);
        i += 1;
    }
    dest
}

unsafe fn clear(dest: *mut u8, n: usize) {
    let mut i = 0usize;
    while i < n {
        ptr::write_volatile(dest.add(i), 0);
        i += 1;
    }
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memclr(dest: *mut u8, n: usize) {
    clear(dest, n)
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memclr4(dest: *mut u8, n: usize) {
    clear(dest, n)
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memclr8(dest: *mut u8, n: usize) {
    clear(dest, n)
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memset(dest: *mut u8, n: usize, value: i32) {
    let mut i = 0usize;
    while i < n {
        ptr::write_volatile(dest.add(i), value as u8);
        i += 1;
    }
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memset4(dest: *mut u8, n: usize, value: i32) {
    __aeabi_memset(dest, n, value)
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memcpy(dest: *mut u8, src: *const u8, n: usize) {
    memcpy(dest, src, n);
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memcpy4(dest: *mut u8, src: *const u8, n: usize) {
    memcpy(dest, src, n);
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memmove(dest: *mut u8, src: *const u8, n: usize) {
    memmove(dest, src, n);
}
