//! Host-side plumbing for business modules: file access forwarding and the
//! metrics registry.
//!
//! A module never receives a firmware address. It calls the `chaos_*` symbols
//! exported here, and this file is the only place that knows how those map onto
//! the device. That keeps the module source identical when P2 replaces static
//! linking with dynamic loading.

#![allow(dead_code)]

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

use crate::generated_symbols::*;

// ---- file access --------------------------------------------------------

const O_RDONLY: i32 = 0;

type OpenFn = unsafe extern "C" fn(path: *const u8, flags: i32) -> i32;
type ReadFn = unsafe extern "C" fn(fd: i32, buf: *mut c_void, len: u32) -> i32;
type CloseFn = unsafe extern "C" fn(fd: i32) -> i32;

/// Read up to `cap` bytes from `path`. Returns the byte count, or a negative
/// value on any failure. Used by modules; not part of the public SDK yet.
///
/// # Safety
/// `path` must be NUL-terminated and `out` must be valid for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn chaos_fs_read(path: *const u8, out: *mut u8, cap: u32) -> i32 {
    if path.is_null() || out.is_null() || cap == 0 {
        return -1;
    }
    let open: OpenFn = core::mem::transmute(SYMBOLS.nuttx_open);
    let read: ReadFn = core::mem::transmute(SYMBOLS.nuttx_read);
    let close: CloseFn = core::mem::transmute(SYMBOLS.nuttx_close);

    let fd = open(path, O_RDONLY);
    if fd < 0 {
        return -1;
    }
    let mut total: u32 = 0;
    while total < cap {
        let n = read(fd, out.add(total as usize).cast::<c_void>(), cap - total);
        if n <= 0 {
            break;
        }
        total += n as u32;
    }
    close(fd);
    if total == 0 {
        -1
    } else {
        total as i32
    }
}

/// Write a byte string to `path`, truncating. Used to report module state back
/// to the loader's log page — without a channel like this, a failed injection is
/// indistinguishable from one the user never asked for.
///
/// # Safety
/// `path` must be NUL-terminated.
pub unsafe fn fs_write_file(path: *const u8, bytes: &[u8]) -> bool {
    let fd = platform_fs_open(path, platform::O_WRONLY | platform::O_CREAT | platform::O_TRUNC, 0o644);
    if fd < 0 {
        return false;
    }
    let n = platform_fs_write(fd, bytes.as_ptr().cast::<c_void>(), bytes.len() as u32);
    platform_fs_close(fd);
    n == bytes.len() as i32
}

use crate::platform;
use crate::platform::{fs_close as platform_fs_close, fs_open as platform_fs_open,
                     fs_write as platform_fs_write};

// ---- metrics registry ---------------------------------------------------

static CPU_VALID: AtomicBool = AtomicBool::new(false);
static CPU_PCT: AtomicI32 = AtomicI32::new(-1);
static MEM_USED_KB: AtomicU32 = AtomicU32::new(0);
static MEM_TOTAL_KB: AtomicU32 = AtomicU32::new(0);

/// Published by the resource-monitor module. A negative `cpu_pct` or a zero
/// memory total means "this sample has nothing usable" and the UI shows `--`.
///
/// # Safety
/// Plain FFI entry point; safe to call from the UI thread.
#[no_mangle]
pub unsafe extern "C" fn chaos_metrics_publish(cpu_pct: i32, mem_used_kb: u32, mem_total_kb: u32) {
    if cpu_pct >= 0 {
        CPU_PCT.store(cpu_pct, Ordering::Release);
        CPU_VALID.store(true, Ordering::Release);
    } else {
        CPU_VALID.store(false, Ordering::Release);
    }
    if mem_total_kb > 0 {
        MEM_USED_KB.store(mem_used_kb, Ordering::Release);
        MEM_TOTAL_KB.store(mem_total_kb, Ordering::Release);
    } else {
        MEM_TOTAL_KB.store(0, Ordering::Release);
    }
}

pub struct Snapshot {
    pub cpu_pct: Option<i32>,
    pub mem_used_mb: Option<u32>,
    pub mem_total_mb: Option<u32>,
}

pub fn snapshot() -> Snapshot {
    let cpu = if CPU_VALID.load(Ordering::Acquire) {
        Some(CPU_PCT.load(Ordering::Acquire))
    } else {
        None
    };
    let total_kb = MEM_TOTAL_KB.load(Ordering::Acquire);
    let (mem_used_mb, mem_total_mb) = if total_kb > 0 {
        (
            Some(MEM_USED_KB.load(Ordering::Acquire) / 1024),
            Some(total_kb / 1024),
        )
    } else {
        (None, None)
    };
    Snapshot {
        cpu_pct: cpu,
        mem_used_mb,
        mem_total_mb,
    }
}

// ---- number formatting (no_std, no allocator) ---------------------------

/// Write a decimal integer into `out`, returning the slice that was used.
/// `out` must be at least 12 bytes; 10 digits plus NUL is the worst case.
pub fn write_u32(out: &mut [u8], mut value: u32) -> usize {
    let mut tmp = [0u8; 10];
    let mut n = 0;
    if value == 0 {
        tmp[0] = b'0';
        n = 1;
    } else {
        while value > 0 && n < tmp.len() {
            tmp[n] = b'0' + (value % 10) as u8;
            value /= 10;
            n += 1;
        }
    }
    for i in 0..n {
        out[i] = tmp[n - 1 - i];
    }
    n
}

/// Build "NN%" into `buf`, returning a NUL-terminated slice.
pub fn format_percent(buf: &mut [u8; 8], pct: i32) -> Option<&[u8]> {
    if pct < 0 {
        return None;
    }
    let n = write_u32(buf, pct.min(999) as u32);
    buf[n] = b'%';
    buf[n + 1] = 0;
    Some(&buf[..n + 2])
}

/// Build "usedM/totalM" into `buf`, returning a NUL-terminated slice.
pub fn format_usage(buf: &mut [u8; 24], used_mb: u32, total_mb: u32) -> &[u8] {
    let mut n = write_u32(buf, used_mb);
    buf[n] = b'M';
    n += 1;
    buf[n] = b'/';
    n += 1;
    n += write_u32(&mut buf[n..], total_mb);
    buf[n] = b'M';
    n += 1;
    buf[n] = 0;
    &buf[..n + 1]
}
