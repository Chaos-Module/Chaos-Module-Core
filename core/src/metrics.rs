//! Home readout values and formatting, with the static registry used by the
//! legacy P2 probe and its host tests.

#![allow(dead_code)]

#[cfg(any(feature = "p2-probe", test))]
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

pub use crate::io::{chaos_fs_read, fs_write_file};

// ---- metrics registry ---------------------------------------------------

#[cfg(any(feature = "p2-probe", test))]
static CPU_VALID: AtomicBool = AtomicBool::new(false);
#[cfg(any(feature = "p2-probe", test))]
static CPU_TENTHS: AtomicI32 = AtomicI32::new(-1);
#[cfg(any(feature = "p2-probe", test))]
static MEM_USED_KB: AtomicU32 = AtomicU32::new(0);
#[cfg(any(feature = "p2-probe", test))]
static MEM_TOTAL_KB: AtomicU32 = AtomicU32::new(0);
#[cfg(any(feature = "p2-probe", test))]
static STORAGE_USED_KB: AtomicU32 = AtomicU32::new(0);
#[cfg(any(feature = "p2-probe", test))]
static STORAGE_TOTAL_KB: AtomicU32 = AtomicU32::new(0);

/// P1 host contract: CPU in tenths of a percent, capacities in KiB. Only the
/// resource module owns sampling; this registry validates and stores samples.
#[cfg(any(feature = "p2-probe", test))]
#[no_mangle]
pub unsafe extern "C" fn chaos_resource_publish_v1(
    cpu_tenths: i32, mem_used_kb: u32, mem_total_kb: u32,
    storage_used_kb: u32, storage_total_kb: u32,
) {
    CPU_VALID.store((0..=1000).contains(&cpu_tenths), Ordering::Release);
    CPU_TENTHS.store(cpu_tenths, Ordering::Release);
    for (used, total, used_slot, total_slot) in [
        (mem_used_kb, mem_total_kb, &MEM_USED_KB, &MEM_TOTAL_KB),
        (storage_used_kb, storage_total_kb, &STORAGE_USED_KB, &STORAGE_TOTAL_KB),
    ] {
        used_slot.store(used, Ordering::Release);
        total_slot.store(if used <= total { total } else { 0 }, Ordering::Release);
    }
}

pub struct Snapshot {
    pub cpu_tenths: Option<i32>,
    pub memory_kib: Option<(u32, u32)>,
    pub storage_kib: Option<(u32, u32)>,
}

#[cfg(any(feature = "p2-probe", test))]
pub fn snapshot() -> Snapshot {
    fn usage(used: &AtomicU32, total: &AtomicU32) -> Option<(u32, u32)> {
        let total = total.load(Ordering::Acquire);
        if total == 0 { None } else { Some((used.load(Ordering::Acquire), total)) }
    }
    Snapshot {
        cpu_tenths: if CPU_VALID.load(Ordering::Acquire) {
            Some(CPU_TENTHS.load(Ordering::Acquire))
        } else { None },
        memory_kib: usage(&MEM_USED_KB, &MEM_TOTAL_KB),
        storage_kib: usage(&STORAGE_USED_KB, &STORAGE_TOTAL_KB),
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

/// Preserve the one decimal place supplied by NuttX cpuload.
pub fn format_percent(buf: &mut [u8; 8], tenths: i32) -> Option<&[u8]> {
    if !(0..=1000).contains(&tenths) { return None; }
    let n = write_u32(buf, tenths as u32 / 10);
    buf[n] = b'.';
    buf[n + 1] = b'0' + (tenths % 10) as u8;
    buf[n + 2] = b'%';
    buf[n + 3] = 0;
    Some(&buf[..n + 4])
}

pub fn format_usage(buf: &mut [u8; 24], used_kib: u32, total_kib: u32) -> &[u8] {
    fn amount(out: &mut [u8], kib: u32) -> usize {
        if kib < 1024 {
            let n = write_u32(out, kib);
            out[n] = b'K';
            n + 1
        } else {
            let n = write_u32(out, kib / 1024);
            out[n] = b'.';
            out[n + 1] = b'0' + ((kib % 1024) * 10 / 1024) as u8;
            out[n + 2] = b'M';
            n + 3
        }
    }
    let n = amount(buf, used_kib);
    buf[n] = b'/';
    let end = n + 1 + amount(&mut buf[n + 1..], total_kib);
    buf[end] = 0;
    &buf[..=end]
}
