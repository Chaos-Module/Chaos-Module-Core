// SPDX-License-Identifier: Apache-2.0
//! Time only. P67 .043 RMC uses mktime seconds. Other GNSS publishers may
//! supply Unix ms or us. Only the boot field is unconditionally microseconds.
pub const LEN: usize = 72;
pub const HOLD_MS: u64 = 20_000;
pub const TIMEOUT_MS: u64 = 120_000;
pub const ZERO: u32 = 1;
pub const INVALID: u32 = 2;
pub const STALE: u32 = 3;
pub const FEW: u32 = 4;
pub const JUMP: u32 = 5;
pub const RANGE: u32 = 6;
pub const GOOD: u32 = 0;
pub const RMC: u32 = 1;
pub const MILLIS: u32 = 2;
pub const MICROS: u32 = 3;
const MIN: i64 = 1_704_067_200;
const MAX: i64 = 4_102_444_800;
pub const fn usable(ms: u64) -> bool {
    ms >= MIN as u64 * 1000 && ms < MAX as u64 * 1000
}
#[derive(Clone, Copy, Default)]
pub struct Fix {
    pub boot: u64,
    pub utc: u64,
    pub used: u32,
    pub streak: u32,
    pub reason: u32,
    pub unit: u32,
    pub raw: u64,
}
// Cortex M33: avoid libgcc __aeabi_uldivmod. Each limb fits in 32 bits.
pub fn div1000(x: u64) -> u64 {
    let mut q = 0u64;
    let mut carry = 0u32;
    for shift in [48, 32, 16, 0] {
        let limb = (carry << 16) | ((x >> shift) as u16 as u32);
        q = (q << 16) | u64::from(limb / 1000);
        carry = limb % 1000;
    }
    q
}
pub fn normalize(raw: u64) -> Option<(u32, u64)> {
    // Only disjoint, plausible Unix scales. No offset search, no fallback
    // to the watch wall clock. RMC is still a local-calendar encoding here.
    if ((MIN - 86400) as u64..(MAX + 86400) as u64).contains(&raw) {
        Some((RMC, raw * 1000))
    } else if usable(raw) {
        Some((MILLIS, raw))
    } else if usable(div1000(raw)) {
        Some((MICROS, div1000(raw)))
    } else {
        None
    }
}
// Interpret broken-down *RMC fields* as UTC, after localtime_r undid the
// stock mktime conversion. No timezone guess, device wall clock or libc mktime.
pub fn civil_utc(y: u32, m: u32, d: u32, h: u32, min: u32, s: u32) -> Option<i64> {
    if !(2024..=2099).contains(&y) || !(1..=12).contains(&m) || h >= 24 || min >= 60 || s >= 60 {
        return None;
    }
    let leap = y % 4 == 0;
    let lens = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if d == 0 || d > lens[(m - 1) as usize] {
        return None;
    }
    let mut days = (y - 2024) * 365 + (y - 2024 + 3) / 4 + d - 1;
    for k in 1..m {
        days += lens[(k - 1) as usize]
    }
    Some(MIN + i64::from(days) * 86400 + i64::from(h * 3600 + min * 60 + s))
}
impl Fix {
    pub fn feed(&mut self, data: &[u8; LEN], now: u64, started: u64) -> bool {
        let boot = div1000(u64::from_le_bytes(data[0..8].try_into().unwrap()));
        let raw = u64::from_le_bytes(data[8..16].try_into().unwrap());
        let used = u32::from_le_bytes(data[60..64].try_into().unwrap());
        let (unit, utc) = normalize(raw).unwrap_or((0, 0));
        let bad = if boot == 0 || boot < started || boot > now || now - boot > 1800 {
            STALE
        } else if raw == 0 {
            ZERO
        } else if unit == 0 {
            RANGE
        } else if used > 128 {
            INVALID
        } else if used < 4 {
            FEW
        } else {
            GOOD
        };
        if bad != GOOD {
            *self = Self {
                used: if used <= 128 { used } else { 0 },
                reason: bad,
                unit,
                raw,
                ..Self::default()
            };
            return false;
        }
        if self.streak != 0 && unit == self.unit && utc == self.utc {
            // Repeated RMC within one second never advances the counter or
            // refreshes the age of the previous time observation.
            if boot >= self.boot && boot - self.boot < 1500 {
                return false;
            }
        }
        let mut count = 1;
        let mut reason = GOOD;
        if self.streak != 0 {
            let dt = boot.saturating_sub(self.boot);
            let du = utc.saturating_sub(self.utc);
            let timing = if unit == RMC {
                du >= 1000 && dt.abs_diff(du) <= 350
            } else {
                du > 0 && dt.abs_diff(du) <= 180
            };
            if unit == self.unit && (150..=3500).contains(&dt) && timing {
                count = self.streak.saturating_add(1).min(3);
            } else {
                reason = JUMP
            }
        }
        *self = Self {
            boot,
            utc,
            used,
            streak: count,
            reason,
            unit,
            raw,
        };
        count == 3
    }
    // Restore the RMC wall fields at the *sample instant*, then add the age.
    // ms/us publishers already supply UTC and must not receive this correction.
    pub fn estimate(&self, now: u64, rmc_utc: impl FnOnce(i64) -> Option<i64>) -> Option<i64> {
        let age = now.checked_sub(self.boot)?;
        if age > HOLD_MS || self.streak < 3 || self.reason != GOOD {
            return None;
        }
        let ms = match self.unit {
            RMC => {
                let local = div1000(self.utc) as i64;
                let epoch = rmc_utc(local)?;
                if !(MIN..MAX).contains(&epoch) || epoch.abs_diff(local) > 14 * 3600 {
                    return None;
                }
                epoch as u64 * 1000
            }
            MILLIS | MICROS => self.utc,
            _ => return None,
        };
        let corrected = ms.checked_add(age)?;
        if !usable(corrected) {
            return None;
        }
        Some(div1000(corrected) as i64)
    }
}

pub const LONG_MS: u64 = 600_000;
pub const TRACK_MS: u64 = 120_000;
// A measured foreground positioning interval, NOT evidence that EPO files
// changed. Never extend it on queued duplicates, no-data or a clock jump.
#[derive(Default)]
pub struct Track {
    start: u64,
    last: u64,
}
impl Track {
    pub fn observe(&mut self, f: &Fix, ready: bool) -> bool {
        if f.streak < 3 || f.reason != GOOD {
            *self = Self::default();
            return false;
        }
        if !ready {
            return false;
        }
        if self.start == 0 || f.boot <= self.last || f.boot - self.last > 3500 {
            self.start = f.boot;
        }
        self.last = f.boot;
        self.last - self.start >= TRACK_MS
    }
    pub fn seconds(&self, now: u64) -> u32 {
        if self.last == 0 || now.saturating_sub(self.last) > 3500 {
            0
        } else {
            ((self.last - self.start) as u32) / 1000
        }
    }
}
