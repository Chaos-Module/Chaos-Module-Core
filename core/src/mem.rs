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

use core::{ffi::c_void, ptr};

#[no_mangle]
pub unsafe extern "C" fn memcmp(a: *const c_void, b: *const c_void, n: usize) -> i32 {
    let (a, b) = (a.cast::<u8>(), b.cast::<u8>());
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

// AEABI wrappers must call these ordinary Rust helpers, never the C-named
// memcpy/memmove functions. LLVM recognizes calls to the latter as intrinsics
// and lowers them back to __aeabi_memcpy/__aeabi_memmove on ARM, causing a
// wrapper to call itself forever even though the C implementation is volatile.
#[inline(always)]
unsafe fn copy_bytes(dest: *mut u8, src: *const u8, n: usize) {
    let mut i = 0usize;
    while i < n {
        let v = ptr::read_volatile(src.add(i));
        ptr::write_volatile(dest.add(i), v);
        i += 1;
    }
}

#[inline(always)]
unsafe fn move_bytes(dest: *mut u8, src: *const u8, n: usize) {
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
}

#[no_mangle]
pub unsafe extern "C" fn memcpy(dest: *mut c_void, src: *const c_void, n: usize) -> *mut c_void {
    copy_bytes(dest.cast(), src.cast(), n);
    dest
}

#[no_mangle]
pub unsafe extern "C" fn memmove(dest: *mut c_void, src: *const c_void, n: usize) -> *mut c_void {
    move_bytes(dest.cast(), src.cast(), n);
    dest
}

#[no_mangle]
pub unsafe extern "C" fn memset(dest: *mut c_void, value: i32, n: usize) -> *mut c_void {
    let dest = dest.cast::<u8>();
    let byte = value as u8;
    let mut i = 0usize;
    while i < n {
        ptr::write_volatile(dest.add(i), byte);
        i += 1;
    }
    dest.cast()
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
    copy_bytes(dest, src, n);
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memcpy4(dest: *mut u8, src: *const u8, n: usize) {
    copy_bytes(dest, src, n);
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memcpy8(dest: *mut u8, src: *const u8, n: usize) {
    copy_bytes(dest, src, n);
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memmove(dest: *mut u8, src: *const u8, n: usize) {
    move_bytes(dest, src, n);
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memmove4(dest: *mut u8, src: *const u8, n: usize) {
    move_bytes(dest, src, n);
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memmove8(dest: *mut u8, src: *const u8, n: usize) {
    move_bytes(dest, src, n);
}

// The small ARM build of the signature verifier uses variable-width integer
// shifts. Compose them from word-sized operations so the KO needs no imports.
#[cfg(feature = "signed-updates")]
#[no_mangle]
pub extern "C" fn __aeabi_llsl(value: u64, n: u32) -> u64 {
    let (lo, hi) = (value as u32, (value >> 32) as u32);
    match n {
        0 => value,
        1..=31 => (((hi << n | lo >> (32 - n)) as u64) << 32) | (lo << n) as u64,
        32..=63 => ((lo << (n - 32)) as u64) << 32,
        _ => 0,
    }
}

#[cfg(feature = "signed-updates")]
#[no_mangle]
pub extern "C" fn __aeabi_llsr(value: u64, n: u32) -> u64 {
    let (lo, hi) = (value as u32, (value >> 32) as u32);
    match n {
        0 => value,
        1..=31 => (((hi >> n) as u64) << 32) | (lo >> n | hi << (32 - n)) as u64,
        32..=63 => (hi >> (n - 32)) as u64,
        _ => 0,
    }
}
