//! Firmware adapters for signed-off foreground local fitness edits.
//! All buffers are scoped to one synchronous call on the UI thread.
mod codec;
mod details;
mod vitality;
pub(crate) use details::Edit;
#[cfg(not(any(chaos_p65, chaos_n67)))]
mod guard;
#[cfg(not(any(chaos_p65, chaos_n67)))]
mod live;
#[cfg(any(chaos_p65, chaos_n67))]
mod p65;
#[cfg(any(chaos_p65, chaos_n67))]
use p65 as live;
#[cfg(any(chaos_p65, chaos_n67))]
use p65 as steps;
#[cfg(chaos_p67_v4)]
mod history_v3;
#[cfg(not(chaos_p67_v4))]
mod sleep;
#[cfg(chaos_p67_v4)]
mod sleep_v3;
#[cfg(chaos_p67_v4)]
use sleep_v3 as sleep;
#[cfg(not(any(chaos_p65, chaos_n67)))]
mod steps;
mod storage;
use crate::{cube_intake, cube_pages, cube_runtime, platform};
use codec::{Day, STALE};

fn today() -> Result<Day, i32> {
    let (t, d) = platform::calendar::snapshot().ok_or(-5)?;
    let now = u32::try_from(t).map_err(|_| -22)?;
    let elapsed = d.hour * 3600 + d.minute * 60 + d.second;
    #[cfg(not(any(chaos_p65, chaos_n67)))]
    let offset = unsafe {
        core::ptr::read_volatile(crate::generated_symbols::SYMBOLS.fitness_timezone as *const i32)
    };
    #[cfg(any(chaos_p65, chaos_n67))]
    let offset = {
        // Recover the offset from the same validated local snapshot. This
        // works on either side of UTC midnight and avoids a second RTC read.
        let years = d.year - 1970;
        let days = years * 365 + (d.year - 1969) / 4 + d.day - 1
            + (1..d.month)
                .map(|m| platform::calendar::month_days(d.year, m))
                .sum::<u32>();
        let local = days
            .checked_mul(86400)
            .and_then(|n| n.checked_add(elapsed))
            .ok_or(STALE)?;
        let seconds = i32::try_from(i64::from(local) - t).map_err(|_| STALE)?;
        if seconds % 900 != 0 {
            return Err(STALE);
        }
        seconds / 900
    };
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

unsafe fn run_record(owner: u32, op: u32, edit: *mut Edit, size: u32) -> Result<(), i32> {
    if !cube_runtime::is_ui_owner()
        || !cube_pages::callback_owner(owner)
        || (matches!(op, 2 | 4) && !cube_pages::event_owner(owner))
    {
        return Err(-13);
    }
    let index = cube_runtime::owner_index(owner).ok_or(-13)?;
    let (image, active) = cube_runtime::active(index).ok_or(-13)?;
    if active != owner || cube_intake::service_role(index) != 4 {
        return Err(-13);
    }
    if size as usize != core::mem::size_of::<Edit>()
        || !edit.is_aligned()
        || !image.contains_writable(edit as usize, size as usize)
    {
        return Err(-22);
    }
    let request = edit.read();
    if request.version != 1 {
        return Err(-71);
    }
    let day = today()?;
    if day.date != request.date {
        return Err(STALE);
    }
    let (result, refreshed) = match op {
        1 | 2 => sleep::edit(day, (op == 2).then_some(request))?,
        3 | 4 => (live::activity(day, (op == 4).then_some(request))?, true),
        _ => return Err(-22),
    };
    edit.write(result);
    if refreshed {
        Ok(())
    } else {
        Err(-115)
    }
}
pub(crate) unsafe extern "C" fn record(owner: u32, op: u32, edit: *mut Edit, size: u32) -> i32 {
    run_record(owner, op, edit, size).map_or_else(|e| e, |_| 0)
}
