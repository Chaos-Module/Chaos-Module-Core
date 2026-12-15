// SPDX-License-Identifier: Apache-2.0
//! Foreground edits of the single v3 history file. Native migration and
//! outstanding temporary sessions belong to the firmware, never to Core.
use super::{
    codec::{Day, HEADER, MAX_VIEW, STALE},
    details::Edit,
    history_v3 as history,
    storage::{self, Bytes, View},
};
use crate::platform;

const HISTORY: &[u8] = b"/data/fitness/view/sleep/view_sleep_v3\0";
const PENDING: &[u8] = b"/data/fitness/view/sleep/view_sleep_tmp_v3\0";
const STAGING: &[u8] = b"/data/chaos/sleep-history-v3.stage\0";

fn idle(path: &[u8]) -> Result<(), i32> {
    storage::matches(path, &[]).map_err(|e| if e == STALE { -16 } else { e })
}

fn ready(day: Day, creating: bool) -> Result<(), i32> {
    if !super::same_day(day) {
        return Err(STALE);
    }
    // SleepAnalyze merges pending sessions in memory. A snapshot of just
    // the durable file would then be incomplete.
    idle(PENDING)?;
    if creating {
        idle(b"/data/fitness/view/sleep/view_sleep_v2\0")?;
        idle(b"/data/fitness/view/sleep/view_sleep_v1\0")?;
    }
    Ok(())
}

fn load(day: Day) -> Result<Bytes, i32> {
    let view = storage::load(HISTORY, MAX_VIEW, true)?;
    ready(day, view.is_empty())?;
    Ok(view)
}

fn notify(day: Day) -> bool {
    // The v4 app_data_update topic is two words. The second word is the
    // current real-time second. Open only an existing publisher instance.
    let Some(now) = (unsafe { platform::realtime_seconds() }).and_then(|v| u32::try_from(v).ok())
    else {
        return false;
    };
    if !day.contains(now) {
        return false;
    }
    let packet = [0x15u32, now];
    unsafe {
        let fd = platform::fs_open(b"/dev/uorb/app_data_update0\0".as_ptr(), 0x40000402, 0);
        if fd < 0 {
            return false;
        }
        let sent = platform::fs_write(fd, packet.as_ptr().cast(), 8);
        let closed = platform::fs_close(fd);
        sent == 8 && closed == 0
    }
}

fn save(
    day: Day,
    view: &[u8],
    prepare: impl FnOnce(&mut [u8]) -> Result<usize, i32>,
) -> Result<(Edit, bool), i32> {
    let mut next = Bytes::zeroed((view.len().max(HEADER) + history::GROWTH).min(MAX_VIEW))?;
    let n = prepare(&mut next)?;
    let saved = history::read(day, &next[..n])?;
    storage::single(
        View {
            path: HISTORY,
            temp: STAGING,
            original: view,
            next: &next[..n],
        },
        || ready(day, view.is_empty()),
    )?;
    Ok((saved, notify(day)))
}

pub(super) fn current(day: Day) -> Result<u32, i32> {
    Ok(history::read(day, &load(day)?)?.seconds)
}

pub(super) fn set(day: Day, before: u32, hours: u32, deep: u32) -> Result<u32, i32> {
    let view = load(day)?;
    let (result, sent) = save(day, &view, |out| {
        history::hours(day, &view, before, hours, deep, out)
    })?;
    if sent {
        Ok(result.seconds)
    } else {
        Err(-115)
    }
}

pub(super) fn edit(day: Day, wanted: Option<Edit>) -> Result<(Edit, bool), i32> {
    let view = load(day)?;
    match wanted {
        None => Ok((history::read(day, &view)?, true)),
        Some(w) => save(day, &view, |out| history::prepare(day, &view, w, out)),
    }
}
