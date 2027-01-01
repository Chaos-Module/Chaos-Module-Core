// SPDX-License-Identifier: Apache-2.0
//! V1 local views for P65 and N67. Only edit the AP's
//! dated local presentation. Reload through the stock Vigor file reader so
//! charts and cached totals come from the same snapshot.
use super::{
    codec::*,
    details::Edit,
    storage::{self, Bytes, View},
    vitality::{read_file, Totals},
};
use crate::{generated_symbols::SYMBOLS, platform::directory::ensure_directory};

pub(super) fn ensure_view(sleep: bool) -> Result<(), i32> {
    let leaf = if sleep {
        b"/data/fitness/view/sleep\0"
    } else {
        b"/data/fitness/view/vigor\0"
    };
    for path in [b"/data/fitness\0".as_slice(), b"/data/fitness/view\0", leaf] {
        if !ensure_directory(path) {
            return Err(-5);
        }
    }
    Ok(())
}

fn load(day: Day, path: &[u8]) -> Result<(Bytes, Bytes, Totals), i32> {
    let original = storage::load(path, VIGOR, true)?;
    let mut next = Bytes::zeroed(VIGOR)?;
    if original.is_empty() {
        next[2..4].copy_from_slice(&[VIGOR_VERSION, 11]);
        put(&mut next, 8, day.now);
        next[14..16].copy_from_slice(&(VIGOR_SIZE as u16).to_le_bytes());
        put(&mut next, 16, 1);
    } else {
        if original.len() != VIGOR || u32_at(&original, 16) != 1 {
            return Err(INVALID);
        }
        next.copy_from_slice(&original);
    }
    let totals = read_file(day, &next)?;
    Ok((original, next, totals))
}

fn publish(day: Day, path: &[u8], original: &[u8], next: &[u8]) -> Result<(), i32> {
    ensure_view(false)?;
    storage::single(
        View {
            path,
            temp: b"/data/chaos/vigor.stage\0",
            original,
            next,
        },
        || {
            if super::same_day(day) {
                Ok(())
            } else {
                Err(STALE)
            }
        },
    )?;
    // The native updater has no result. The storage transaction above is
    // authoritative even when the native app has not opened yet.
    unsafe {
        let refresh: unsafe extern "C" fn() = core::mem::transmute(SYMBOLS.fitness_reload_vigor);
        refresh();
    }
    Ok(())
}
fn pending(view: &[u8]) -> u32 {
    if view[HEADER + COUNTS + 3] == 0 {
        0
    } else {
        half(view, HEADER + DELTA) as u32
    }
}
fn steps(view: &[u8]) -> Result<u32, i32> {
    u32_at(view, HEADER + VIGOR_BASE)
        .checked_add(pending(view))
        .filter(|&x| x <= 999999)
        .ok_or(INVALID)
}
pub(super) fn current(day: Day) -> Result<u32, i32> {
    let mut name = [0; 64];
    let (_, view, _) = load(day, day.path(&mut name, false))?;
    steps(&view)
}
pub(super) fn set(day: Day, before: u32, value: u32) -> Result<u32, i32> {
    if value > 999999 {
        return Err(-22);
    }
    let mut name = [0; 64];
    let path = day.path(&mut name, false);
    let (original, mut next, _) = load(day, path)?;
    if steps(&next)? != before {
        return Err(STALE);
    }
    let base = value.checked_sub(pending(&next)).ok_or(-16)?;
    put(&mut next, HEADER + VIGOR_BASE, base);
    publish(day, path, &original, &next)?;
    steps(&next)
}
pub(super) fn activity(day: Day, requested: Option<Edit>) -> Result<Edit, i32> {
    let mut name = [0; 64];
    let path = day.path(&mut name, false);
    let (original, mut next, totals) = load(day, path)?;
    let snapshot = |v: Totals, bytes: &[u8]| Edit {
        revision: super::details::revision(bytes, &[]),
        ..v.snapshot(day)
    };
    // For a missing file the timestamp in the synthesized header changes
    // on each read. Tie the revision to the bytes actually read from disk.
    let current = snapshot(totals, &original);
    let Some(mut wanted) = requested else {
        return Ok(current);
    };
    if current.revision != wanted.revision {
        return Err(STALE);
    }
    wanted.revision = totals.snapshot(day).revision;
    let changed = totals.next(day, wanted)?;
    let [kcal, counts] = changed.stored(u32_at(&next, HEADER + COUNTS));
    put(&mut next, HEADER + VIGOR_BASE + 4, kcal);
    put(&mut next, HEADER + COUNTS, counts);
    if read_file(day, &next)? != changed {
        return Err(INVALID);
    }
    publish(day, path, &original, &next)?;
    Ok(snapshot(changed, &next))
}
