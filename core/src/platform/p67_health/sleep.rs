use super::{
    codec::*,
    storage::{load, pair, Bytes, View},
};
#[cfg(any(chaos_p65, chaos_n67))]
const HISTORY: &[u8] = b"/data/fitness/view/sleep/view_sleep_v1\0";
#[cfg(not(any(chaos_p65, chaos_n67)))]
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
    #[cfg(any(chaos_p65, chaos_n67))]
    super::p65::ensure_view(true)?;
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
    // The native sleep app populates a process-lifetime snapshot at boot
    // and on DATA_TYPE_SLEEP_HISTORY. Closing and reopening it is insufficient.
    if !notify(day) {
        return Err(-115);
    }
    Ok(value)
}

fn notify(_day: Day) -> bool {
    use crate::platform;
    #[cfg(not(any(chaos_p65, chaos_n67)))]
    let packet = [0x15u32, _day.now, _day.date];
    // P65 app_data_update declares one byte. The sleep listener consumes
    // exactly the type byte and reloads the dated history on the UI thread.
    #[cfg(any(chaos_p65, chaos_n67))]
    let packet = [0x15u8];
    let bytes = core::mem::size_of_val(&packet);
    unsafe {
        // Open the existing instance with our own nonblocking publisher fd.
        // Never register a new topic or reuse a fitness-task descriptor.
        let fd = platform::fs_open(b"/dev/uorb/app_data_update0\0".as_ptr(), 0x40000402, 0);
        if fd < 0 {
            return false;
        }
        let sent = platform::fs_write(fd, packet.as_ptr().cast(), bytes as _);
        let closed = platform::fs_close(fd);
        sent == bytes as _ && closed == 0
    }
}

#[cfg(not(chaos_p67_v4))]
pub(super) fn edit(
    day: Day,
    wanted: Option<super::details::Edit>,
) -> Result<(super::details::Edit, bool), i32> {
    use super::details::{prepare_sleep, read_sleep};
    let mut name = [0; 64];
    let path = day.path(&mut name, true);
    let view = load(HISTORY, MAX_VIEW, true)?;
    let stages = load(path, MAX_STAGE, true)?;
    let Some(wanted) = wanted else {
        return Ok((read_sleep(day, &view, &stages)?, true));
    };
    let mut next = Bytes::zeroed((view.len().max(HEADER) + RECORD).min(MAX_VIEW))?;
    let mut detail = Bytes::zeroed((stages.len().max(1) + STAGE).min(MAX_STAGE))?;
    let (n, m, _) = prepare_sleep(day, wanted, &view, &stages, &mut next, &mut detail)?;
    let saved = read_sleep(day, &next[..n], &detail[..m])?;
    #[cfg(any(chaos_p65, chaos_n67))]
    super::p65::ensure_view(true)?;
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
    Ok((saved, notify(day)))
}
