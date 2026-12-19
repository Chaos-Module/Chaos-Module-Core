// SPDX-License-Identifier: Apache-2.0
//! Intervals between distinct scrim draw events, not display scanout or
//! timer invocations. Only the UI owner records and reads this short history.
use core::sync::atomic::{AtomicU16, AtomicUsize, Ordering::Relaxed};

const WINDOW: usize = 120;
static HISTORY: [AtomicU16; WINDOW] = [const { AtomicU16::new(0) }; WINDOW];
static NEXT: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn record(ms: u32) {
    if (1..1_000).contains(&ms) {
        let i = NEXT.load(Relaxed);
        HISTORY[i].store(ms as u16, Relaxed);
        NEXT.store(if i + 1 == WINDOW { 0 } else { i + 1 }, Relaxed);
    }
}

// Formatting runs only when opening Motion Preview, never on the draw path.
pub(crate) fn readout(out: &mut [u8; 80]) -> Option<&[u8]> {
    let mut total = 0;
    let mut count = 0;
    let mut peak = 0;
    let mut slow = 0;
    for gap in &HISTORY {
        let ms = gap.load(Relaxed) as u32;
        total += ms;
        count += u32::from(ms != 0);
        peak = peak.max(ms);
        slow += u32::from(ms > 20);
    }
    if count == 0 {
        return None;
    }
    let mean = (10 * total + count / 2) / count;
    let mut n = 0;
    for (prefix, value) in [
        ("平均 ", mean / 10),
        (".", mean % 10),
        (" ms\n最长 ", peak),
        (" ms\n>20 ms  ", slow),
        ("/", count),
    ] {
        out[n..n + prefix.len()].copy_from_slice(prefix.as_bytes());
        n += prefix.len();
        n += crate::metrics::write_u32(&mut out[n..], value);
    }
    out[n] = 0;
    Some(&out[..=n])
}

#[cfg(test)]
pub(crate) fn reset() {
    for gap in &HISTORY {
        gap.store(0, Relaxed);
    }
    NEXT.store(0, Relaxed);
}
