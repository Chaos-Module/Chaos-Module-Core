//! Resolve volatile native state afresh for each operation. No retained native
//! reference, dispatch through another task's fd or synthetic sensor event.
use super::codec::{Day, STALE, VIGOR};
use crate::generated_symbols::SYMBOLS as S;
use core::{mem::transmute, ptr};
const UNAVAILABLE: i32 = -19;
fn critical<T>(f: impl FnOnce() -> Result<T, i32>) -> Result<T, i32> {
    unsafe {
        let lock: unsafe extern "C" fn() -> i32 = transmute(S.nuttx_sched_lock);
        let unlock: unsafe extern "C" fn() -> i32 = transmute(S.nuttx_sched_unlock);
        if lock() != 0 {
            return Err(-16);
        }
        let result = f();
        unlock();
        result
    }
}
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
        if !ram(owner, 0x70) || word(owner) != S.fitness_vigor_type {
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Snapshot {
    fields: [usize; 6],
    values: [u32; 6],
    pending: u32,
    minute: u32,
    owner: usize,
}
impl Snapshot {
    /// Requires the scheduler guard. Verify the complete owner chain before
    /// deriving an address and recheck it before writing after any file I/O.
    unsafe fn capture(day: Day) -> Result<Self, i32> {
        let a = object(S.fitness_allday_slot, 12, S.fitness_allday_db_type)?;
        let b = object(S.fitness_daily_slot, 12, S.fitness_daily_db_type)?;
        let all = word(a + 8);
        let daily = word(b + 8).checked_sub(8).ok_or(UNAVAILABLE)?;
        if all != S.fitness_counters || !ram(daily, 0x140) || word(daily) != S.fitness_daily_type {
            return Err(UNAVAILABLE);
        }
        let owner = vigor()?;
        let head = word(owner + 0x40);
        if !ram(head, VIGOR)
            || head != word(owner + 0x2c)
            || head + 24 != word(owner + 0x44)
            || word(head) >> 16 != 0xb01
            || word(head + 12) >> 16 != 364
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
        let pending = word(payload + 0x144) as u32 & 65535;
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
        if self.values[0] != self.values[1] || self.values[0] != self.values[2] {
            return Err(-16);
        }
        value.checked_sub(self.pending).ok_or(-16)
    }
    pub fn publish(self, day: Day, target: u32) -> Result<(), i32> {
        let base = self.committed(target)?;
        let new = [target, target, target, base, target, target];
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
