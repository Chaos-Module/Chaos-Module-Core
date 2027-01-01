// SPDX-License-Identifier: Apache-2.0
//! Convert stored Vigor totals into the same units consumed by the system UI.
//! Keep charts, current-minute contributions and the slot byte intact.
use super::{codec::*, details::*};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Totals {
    pub kcal: u32,
    pub minutes: u32,
    pub hours: u32,
    pub minute_kcal: u32,
    pub current_hour: u32,
}
impl Totals {
    pub fn read(base: [u32; 2], delta: u32, stand: u32, hour: u32) -> Result<Self, i32> {
        let slot = base[1] >> 24;
        if slot > 48 || (slot != 0 && (hour > 1 || stand > 1)) {
            return Err(INVALID);
        }
        let minute_kcal = if slot == 0 { 0 } else { delta };
        // P65 v1 and P67 v3 apply the in-progress hour only for a standing minute.
        let current_hour = if slot == 0 || (cfg!(any(chaos_p65, chaos_n67, chaos_p67_v4)) && stand == 0) {
            0
        } else {
            stand ^ hour
        };
        let kcal = base[0].checked_add(minute_kcal).ok_or(INVALID)?;
        let minutes = base[1] & 65535;
        let hours = (base[1] >> 16 & 255) + current_hour;
        if kcal > 99999 || minutes > 1440 || hours > 24 {
            return Err(INVALID);
        }
        Ok(Self {
            kcal,
            minutes,
            hours,
            minute_kcal,
            current_hour,
        })
    }
    pub fn snapshot(self, day: Day) -> Edit {
        let mut e = Edit {
            date: day.date,
            version: 1,
            calories: self.kcal,
            intensity: self.minutes,
            standing: self.hours,
            ..Default::default()
        };
        e.revision = (self.kcal * 1441 + self.minutes) * 25 + self.hours;
        e
    }
    pub fn next(mut self, day: Day, v: Edit) -> Result<Self, i32> {
        if self.snapshot(day).revision != v.revision || day.date != v.date {
            return Err(STALE);
        }
        if v.changed == 0 || v.changed & !(CALORIES | INTENSITY | STAND) != 0 {
            return Err(-22);
        }
        if v.changed & CALORIES != 0 {
            self.kcal = v.calories;
        }
        if v.changed & INTENSITY != 0 {
            self.minutes = v.intensity;
        }
        if v.changed & STAND != 0 {
            self.hours = v.standing;
        }
        if self.kcal > 99999 || self.minutes > 1440 || self.hours > 24 {
            return Err(-22);
        }
        if self.kcal < self.minute_kcal || self.hours < self.current_hour {
            return Err(-16);
        }
        Ok(self)
    }
    pub fn stored(self, slot_word: u32) -> [u32; 2] {
        [
            self.kcal - self.minute_kcal,
            (slot_word & 0xff00_0000) | self.minutes | ((self.hours - self.current_hour) << 16),
        ]
    }
    pub fn owner(self) -> [u32; 2] {
        // All allowed integer calorie totals have exact binary32 encodings.
        // Core is a soft-float KO and cannot import __aeabi_ui2f.
        let bits = if self.kcal == 0 {
            0
        } else {
            let exponent = 31 - self.kcal.leading_zeros();
            ((127 + exponent) << 23) | ((self.kcal << (23 - exponent)) & 0x7fffff)
        };
        [bits, self.minutes | (self.hours << 16)]
    }
}

pub(super) fn read_file(day: Day, buf: &[u8]) -> Result<Totals, i32> {
    if buf.len() != VIGOR
        || buf[2..4] != [VIGOR_VERSION, 11]
        || (u32_at(buf, 12) >> 16) as usize != VIGOR_SIZE
    {
        return Err(INVALID);
    }
    if !day.contains(u32_at(buf, 8)) {
        return Err(STALE);
    }
    let p = &buf[HEADER..];
    let slot = usize::from(p[COUNTS + 3]);
    if slot > 48 {
        return Err(INVALID);
    }
    let flag = p[HOUR_FLAGS + slot.saturating_sub(1) / 2];
    Totals::read(
        [u32_at(p, VIGOR_BASE + 4), u32_at(p, COUNTS)],
        u32_at(p, DELTA) >> 16,
        u32::from(p[DELTA + 6]),
        u32::from(flag),
    )
}
