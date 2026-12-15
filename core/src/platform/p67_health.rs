//! P67 .043 adapter for signed-off foreground local fitness edits.
//! All buffers are scoped to one synchronous call on the UI thread.
mod codec;
mod live;
mod sleep;
mod steps;
mod storage;
use crate::{cube_intake, cube_pages, cube_runtime, generated_symbols::SYMBOLS, platform};
use codec::{Day, STALE};

fn today() -> Result<Day, i32> {
    let (t, d) = platform::calendar::snapshot().ok_or(-5)?;
    let now = u32::try_from(t).map_err(|_| -22)?;
    let offset = unsafe { core::ptr::read_volatile(SYMBOLS.fitness_timezone as *const i32) };
    let elapsed = d.hour * 3600 + d.minute * 60 + d.second;
    if !(-48..=56).contains(&offset)
        || now.checked_add_signed(offset * 900).ok_or(-22)? % 86400 != elapsed
    {
        return Err(STALE);
    }
    Ok(Day {
        date: d.year * 10000 + d.month * 100 + d.day,
        midnight: now.checked_sub(elapsed).ok_or(-22)?,
        now,
        zone: offset as i8,
    })
}
fn same_day(day: Day) -> bool {
    today().is_ok_and(|d| d.date == day.date && d.midnight == day.midnight && d.now >= day.now)
}

unsafe fn dispatch(
    owner: u32,
    op: u32,
    date: u32,
    before: u32,
    value: u32,
    deep: u32,
) -> Result<u32, i32> {
    if !cube_runtime::is_ui_owner()
        || !cube_pages::callback_owner(owner)
        || cube_runtime::owner_index(owner).map(cube_intake::service_role) != Some(4)
        || (op >= 3 && !cube_pages::event_owner(owner))
    {
        return Err(-13);
    }
    let day = today()?;
    if day.date != date {
        return Err(STALE);
    }
    match op {
        1 => steps::current(day),
        2 => sleep::current(day),
        3 if deep == 0 => steps::set(day, before, value),
        4 => sleep::set(day, before, value, deep),
        _ => Err(-22),
    }
}

pub(crate) unsafe extern "C" fn command(
    owner: u32,
    op: u32,
    date: u32,
    before: u32,
    value: u32,
    deep: u32,
) -> i32 {
    dispatch(owner, op, date, before, value, deep)
        .and_then(|v| i32::try_from(v).map_err(|_| -75))
        .unwrap_or_else(|e| e)
}
