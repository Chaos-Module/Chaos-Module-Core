//! Resolve volatile native state afresh for each operation. No retained native
//! reference, dispatch through another task's fd or synthetic sensor event.
use super::codec::{Day, COUNTS, DELTA, STALE, VIGOR, VIGOR_SIZE, VIGOR_VERSION};
use super::guard::critical;
use crate::generated_symbols::SYMBOLS as S;
use core::ptr;
const UNAVAILABLE: i32 = -19;
fn ram(a: usize, n: usize) -> bool {
    a & 3 == 0
        && a.checked_add(n).is_some_and(|end| {
            (a >= 0x20000000 && end <= 0x20200000) || (a >= 0x3c000000 && end <= 0x40000000)
        })
}
unsafe fn word(a: usize) -> usize {
    ptr::read_volatile(a as *const u32) as usize
}
unsafe fn object(slot: usize, size: usize, class: usize) -> Result<usize, i32> {
    let a = word(slot);
    if !ram(a, size) || word(a) != class {
        return Err(UNAVAILABLE);
    }
    Ok(a)
}
// This registry is shared by buffered views. A node addresses the embedded
// file, not the enclosing Vigor object. Never depend on allocation order.
unsafe fn vigor() -> Result<usize, i32> {
    let root = S.fitness_views;
    let n = word(root + 8);
    if !(1..=64).contains(&n) {
        return Err(UNAVAILABLE);
    }
    let mut pending = [0usize; 14];
    let mut depth = 1;
    pending[0] = word(root + 4);
    let mut result = None;
    let mut seen = 0;
    while depth > 0 {
        depth -= 1;
        let node = pending[depth];
        seen += 1;
        if !ram(node, 20) || seen > n {
            return Err(UNAVAILABLE);
        }
        for child in [word(node), word(node + 4)] {
            if child != 0 {
                if depth >= pending.len() {
                    return Err(UNAVAILABLE);
                }
                pending[depth] = child;
                depth += 1;
            }
        }
        let file = word(node + 16);
        if !ram(file, 24) || word(file) != S.fitness_buffer_type || word(file + 8) != VIGOR {
            continue;
        }
        let owner = file - 0x20;
        if !ram(owner, if cfg!(chaos_p67_v4) { 0xb0 } else { 0x70 })
            || word(owner) != S.fitness_vigor_type
        {
            continue;
        }
        if word(file + 20) != root || word(file + 4) > 0x7fff || result.replace(owner).is_some() {
            return Err(UNAVAILABLE);
        }
    }
    if seen != n {
        return Err(UNAVAILABLE);
    }
    result.ok_or(UNAVAILABLE)
}

// v3 has no second all-day step counter. Its old offset now holds a float.
#[cfg(chaos_p67_v4)]
const SAMPLES: usize = 5;
#[cfg(not(chaos_p67_v4))]
const SAMPLES: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Snapshot {
    fields: [usize; SAMPLES],
    values: [u32; SAMPLES],
    pending: u32,
    minute: u32,
    owner: usize,
}
impl Snapshot {
    /// Requires the memory guard. Verify the complete owner chain before
    /// deriving an address and recheck it before writing after any file I/O.
    unsafe fn capture(day: Day) -> Result<Self, i32> {
        let a = object(S.fitness_allday_slot, 12, S.fitness_allday_db_type)?;
        let b = object(S.fitness_daily_slot, 12, S.fitness_daily_db_type)?;
        let all = word(a + 8);
        let daily = word(b + 8).checked_sub(8).ok_or(UNAVAILABLE)?;
        #[cfg(chaos_p67_v4)]
        {
            let parent = all.checked_sub(48).ok_or(UNAVAILABLE)?;
            if !ram(parent, 200)
                || word(parent) != S.fitness_allday_type
                || daily != object(S.fitness_daily_owner, 432, S.fitness_daily_type)?
            {
                return Err(UNAVAILABLE);
            }
        }
        #[cfg(not(chaos_p67_v4))]
        if all != S.fitness_counters || !ram(daily, 0x140) || word(daily) != S.fitness_daily_type {
            return Err(UNAVAILABLE);
        }
        let owner = vigor()?;
        let head = word(owner + 0x40);
        if !ram(head, VIGOR)
            || head != word(owner + 0x2c)
            || head + 24 != word(owner + 0x44)
            || word(head) >> 16 != (0xb00 | usize::from(VIGOR_VERSION))
            || word(head + 12) >> 16 != VIGOR_SIZE
        {
            return Err(UNAVAILABLE);
        }
        let minute = word(head + 8) as u32;
        if !day.contains(minute)
            || !day.contains(word(daily + 8) as u32)
            || word(owner + 0x1c) as u32 != day.date % 100
        {
            return Err(STALE);
        }
        let payload = head + 24;
        let slot = word(payload + COUNTS) >> 24;
        if slot > 48 {
            return Err(UNAVAILABLE);
        }
        let pending = if cfg!(chaos_p67_v4) && slot == 0 {
            0
        } else {
            word(payload + DELTA) as u32 & 65535
        };
        #[cfg(chaos_p67_v4)]
        let fields = [
            all + 8,
            daily + 0x40,
            payload,
            owner + 0x50,
            S.fitness_activity + 0x6c,
        ];
        #[cfg(not(chaos_p67_v4))]
        let fields = [
            all + 8,
            all + 0x24,
            daily + 0x3c,
            payload,
            owner + 0x50,
            S.fitness_activity + 0x6c,
        ];
        let values = fields.map(|at| word(at) as u32);
        Ok(Self {
            fields,
            values,
            pending,
            minute,
            owner,
        })
    }
    pub fn read(day: Day) -> Result<Self, i32> {
        critical(|| unsafe { Self::capture(day) })
    }
    pub fn count(&self) -> u32 {
        self.values[0]
    }
    pub fn committed(&self, value: u32) -> Result<u32, i32> {
        if self.values[..SAMPLES - 3]
            .iter()
            .any(|&n| n != self.values[0])
        {
            return Err(-16);
        }
        value.checked_sub(self.pending).ok_or(-16)
    }
    pub fn publish(self, day: Day, target: u32) -> Result<(), i32> {
        let base = self.committed(target)?;
        let mut new = [target; SAMPLES];
        new[SAMPLES - 3] = base;
        critical(|| unsafe {
            if Self::capture(day)? != self {
                return Err(STALE);
            }
            for (at, v) in self.fields.into_iter().zip(new) {
                ptr::write_volatile(at as *mut u32, v);
            }
            if self.fields.map(|at| word(at) as u32) != new {
                for (at, v) in self.fields.into_iter().zip(self.values) {
                    ptr::write_volatile(at as *mut u32, v);
                }
                return Err(-5);
            }
            Ok(())
        })
    }
}

#[cfg(not(chaos_p67_v4))]
use super::{
    codec::*,
    details::Edit,
    storage,
    vitality::{read_file, Totals},
};

/// One capture per side of the VFS transaction. The memory guard covers
/// the object chain and small aligned words, never heap allocation or I/O.
#[cfg(not(chaos_p67_v4))]
#[derive(PartialEq, Eq)]
struct Activity {
    fields: [usize; 7],
    words: [u32; 7],
    totals: Totals,
    minute: u32,
    pending: u32,
    hour_flag: u32,
}
#[cfg(not(chaos_p67_v4))]
impl Activity {
    unsafe fn capture(day: Day) -> Result<Self, i32> {
        let s = Snapshot::capture(day)?;
        let p = s.fields[3];
        let a = S.fitness_activity;
        let fields = [
            p + 4,
            p + 8,
            s.owner + 0x58,
            s.owner + 0x5c,
            a + 4,
            a + 0x13c,
            a + 0xd4,
        ];
        let words = fields.map(|at| word(at) as u32);
        let slot = words[1] >> 24;
        if slot > 48 {
            return Err(INVALID);
        }
        let hour_flag =
            ptr::read_volatile((p + 0x12c + slot.saturating_sub(1) as usize / 2) as *const u8)
                as u32;
        let pending = word(p + 0x144) as u32;
        let stand = word(p + 0x148) as u32 >> 16 & 255;
        let totals = Totals::read([words[0], words[1]], pending >> 16, stand, hour_flag)?;
        Ok(Self {
            fields,
            words,
            totals,
            minute: s.minute,
            pending,
            hour_flag,
        })
    }
    unsafe fn publish(&self, day: Day, next: Totals) -> Result<(), i32> {
        if Self::capture(day)? != *self {
            return Err(STALE);
        }
        let [kcal, counts] = next.stored(self.words[1]);
        let [float, pair] = next.owner();
        let values = [
            kcal,
            counts,
            float,
            pair,
            next.kcal,
            next.minutes,
            next.hours,
        ];
        for (at, v) in self.fields.into_iter().zip(values) {
            ptr::write_volatile(at as *mut u32, v);
        }
        if self.fields.map(|at| word(at) as u32) != values {
            for (at, v) in self.fields.into_iter().zip(self.words) {
                ptr::write_volatile(at as *mut u32, v);
            }
            return Err(-5);
        }
        Ok(())
    }
}

#[cfg(not(chaos_p67_v4))]
pub(super) fn activity(day: Day, wanted: Option<Edit>) -> Result<Edit, i32> {
    let current = critical(|| unsafe { Activity::capture(day) })?;
    let Some(wanted) = wanted else {
        return Ok(current.totals.snapshot(day));
    };
    let next = current.totals.next(day, wanted)?;
    let mut name = [0; 64];
    let path = day.path(&mut name, false);
    let mut data = storage::load(path, VIGOR, false)?;
    let old = read_file(day, &data)?;
    // Native file flushes can trail the live minute. Apply only the requested
    // totals against each snapshot's own delta, never transplant its slot.
    let disk = old.next(
        day,
        Edit {
            revision: old.snapshot(day).revision,
            ..wanted
        },
    )?;
    let offsets = [HEADER + 4, HEADER + 8];
    let before = offsets.map(|i| u32_at(&data, i));
    let after = disk.stored(before[1]);
    let apply = (|| {
        for (i, &offset) in offsets.iter().enumerate() {
            if before[i] != after[i] {
                storage::patch(path, &mut data, offset, after[i])?;
            }
        }
        storage::matches(path, &data)?;
        if read_file(day, &data)? != disk || !super::same_day(day) {
            return Err(STALE);
        }
        critical(|| unsafe { current.publish(day, next) })?;
        Ok(next.snapshot(day))
    })();
    if apply.is_err() {
        let mut restored = true;
        for (i, &offset) in offsets.iter().enumerate().rev() {
            if u32_at(&data, offset) != before[i] {
                restored &= storage::patch(path, &mut data, offset, before[i]).is_ok();
            }
        }
        if !restored {
            return Err(-117);
        }
    }
    apply
}
