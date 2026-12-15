use super::{
    codec::*,
    storage::{load, pair, Bytes, View},
};
const HISTORY: &[u8] = b"/data/fitness/view/sleep/view_sleep_v2\0";
const HISTORY_TEMP: &[u8] = b"/data/chaos/sleep-history.stage\0";
const DETAIL_TEMP: &[u8] = b"/data/chaos/sleep-detail.stage\0";

pub(super) fn current(day: Day) -> Result<u32, i32> {
    let view = load(HISTORY, MAX_VIEW, true)?;
    Ok(primary(day, &view)?.map_or(0, |(_, s)| s.seconds))
}
pub(super) fn set(day: Day, before: u32, hours: u32, deep: u32) -> Result<u32, i32> {
    let view = load(HISTORY, MAX_VIEW, true)?;
    if primary(day, &view)?.map_or(0, |(_, s)| s.seconds) != before {
        return Err(STALE);
    }
    let mut name = [0; 64];
    let path = day.path(&mut name, true);
    let stages = load(path, MAX_STAGE, true)?;
    let mut next = Bytes::zeroed((view.len().max(HEADER) + RECORD).min(MAX_VIEW))?;
    let mut detail = Bytes::zeroed((stages.len().max(1) + STAGE).min(MAX_STAGE))?;
    let (n, m) = make_sleep(day, hours, deep, &view, &stages, &mut next, &mut detail)?;
    let value = primary(day, &next[..n])?.ok_or(INVALID)?.1.seconds;
    if value != hours * 3600 {
        return Err(-17);
    }
    pair(
        View {
            path,
            temp: DETAIL_TEMP,
            original: &stages,
            next: &detail[..m],
        },
        View {
            path: HISTORY,
            temp: HISTORY_TEMP,
            original: &view,
            next: &next[..n],
        },
        || super::same_day(day),
    )?;
    Ok(value)
}
