//! Host-side plumbing for business modules: file access forwarding and the
//! metrics registry.
//!
//! A module never receives a firmware address. It calls the `chaos_*` symbols
//! exported here, and this file is the only place that knows how those map onto
//! the device. That keeps the module source identical when P2 replaces static
//! linking with dynamic loading.

#![allow(dead_code)]

use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

pub use crate::io::{chaos_fs_read, fs_write_file};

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
