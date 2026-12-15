use super::{codec::*, live::Snapshot, storage};
const DAILY_DB: &[u8] = b"/data/fitness/cache/database/daily.db\0";
const ALL_DB: &[u8] = b"/data/fitness/cache/database/allday.db\0";

pub(super) fn current(day: Day) -> Result<u32, i32> {
    let n = Snapshot::read(day)?.count();
    if n > i32::MAX as u32 {
        Err(INVALID)
    } else {
        Ok(n)
    }
}

pub(super) fn set(day: Day, before: u32, value: u32) -> Result<u32, i32> {
    if value > 999999 {
        return Err(-22);
    }
    let live = Snapshot::read(day)?;
    if before != live.count() {
        return Err(STALE);
    }
    let mut name = [0; 64];
    let paths = [DAILY_DB, ALL_DB, day.path(&mut name, false)];
    let mut files = [
        storage::load(paths[0], DAILY, false)?,
        storage::load(paths[1], ALL_DAY, false)?,
        storage::load(paths[2], VIGOR, false)?,
    ];
    let old = step_fields(day, [&files[0], &files[1], &files[2]])?;
    #[cfg(not(chaos_p67_v4))]
    let base = live.committed(value)?;
    // A v3 flush can lag the live minute. The stock reader adds the
    // on-disk delta only when a valid half-hour slot is active.
    #[cfg(chaos_p67_v4)]
    let base = {
        live.committed(value)?;
        let pending = if files[2][HEADER + COUNTS + 3] == 0 {
            0
        } else {
            u32_at(&files[2], HEADER + DELTA) & 65535
        };
        value.checked_sub(pending).ok_or(-16)?
    };
    let new = [value, value, base];
    let apply = (|| {
        for i in 0..3 {
            storage::patch(paths[i], &mut files[i], STEP_FIELDS[i], new[i])?;
        }
        for i in 0..3 {
            storage::matches(paths[i], &files[i])?;
        }
        if !super::same_day(day) {
            return Err(STALE);
        }
        live.publish(day, value)?;
        Ok(value)
    })();
    if apply.is_err() {
        let mut restored = true;
        for i in (0..3).rev() {
            if u32_at(&files[i], STEP_FIELDS[i]) != old[i] {
                // patch compares the whole file again. Preserve a newer
                // native write even if this means reporting a conflict.
                restored &= storage::patch(paths[i], &mut files[i], STEP_FIELDS[i], old[i]).is_ok();
            }
        }
        if !restored {
            return Err(-117);
        }
    }
    apply
}
