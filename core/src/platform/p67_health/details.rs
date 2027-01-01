// SPDX-License-Identifier: Apache-2.0
//! Local edit snapshots. Only plain values cross the Cube boundary.
//! Stages, HRV series, personal baselines and other sessions stay private.
use super::codec::*;

pub(super) const RANGE: u32 = 1;
pub(super) const STAGES: u32 = 2;
pub(super) const PULSE: u32 = 4;
pub(super) const OXYGEN: u32 = 8;
pub(super) const BREATH: u32 = 16;
pub(super) const HRV: u32 = 32;
pub(super) const CALORIES: u32 = 64;
pub(super) const INTENSITY: u32 = 128;
pub(super) const STAND: u32 = 256;
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct Edit {
    pub version: u32,
    pub date: u32,
    pub revision: u32,
    pub changed: u32,
    pub seconds: u32,
    pub from: u32,
    pub to: u32,
    pub deep: u32,
    pub rem: u32,
    pub pulse: u32,
    pub oxygen: u32,
    pub breathing: u32,
    pub hrv: u32,
    pub calories: u32,
    pub intensity: u32,
    pub standing: u32,
}
const _: () = assert!(core::mem::size_of::<Edit>() == 64);

// Detect a refresh between opening the form and confirmation. The storage
// layer also compares every byte against its pre-write snapshot.
pub(super) fn revision(a: &[u8], b: &[u8]) -> u32 {
    a.iter().chain(b).fold(0x811c9dc5u32, |n, &v| {
        (n ^ u32::from(v)).wrapping_mul(16777619)
    })
}
fn u16_at(data: &[u8], at: usize) -> u32 {
    u16::from_le_bytes([data[at], data[at + 1]]) as u32
}
fn measurement(raw: u8) -> u32 {
    if raw == 255 {
        0
    } else {
        raw as u32
    }
}
fn stage_ratio(stages: &[u8], session: Session) -> Result<(u32, u32), i32> {
    if stages.is_empty() {
        return Ok((0, 0));
    }
    if stages.len() > MAX_STAGE || stages.len() != 1 + STAGE * (usize::from(stages[0]) + 1) {
        return Err(INVALID);
    }
    let mut found = None;
    for record in stages[1..].chunks_exact(STAGE) {
        let count = u32_at(record, 1440) as usize;
        if count > 120 {
            return Err(INVALID);
        }
        if !session.matches(record) {
            continue;
        }
        if found.is_some() {
            return Err(INVALID);
        }
        let mut seconds = [0u32; 4];
        let mut last = session.start;
        for stage in record[..count * 12].chunks_exact(12) {
            let (start, end) = (u32_at(stage, 4), u32_at(stage, 8));
            if start < last || end <= start || end > session.end || stage[0] > 3 {
                return Err(INVALID);
            }
            seconds[stage[0] as usize] += end - start;
            last = end;
        }
        let asleep = seconds[1] + seconds[2] + seconds[3];
        let ratio = |time: u32| (time * 100 + asleep / 2) / asleep.max(1);
        let deep = ratio(seconds[2]);
        found = Some((deep, ratio(seconds[3]).min(100 - deep)));
    }
    Ok(found.unwrap_or((0, 0)))
}
pub(super) fn read_sleep(day: Day, view: &[u8], stages: &[u8]) -> Result<Edit, i32> {
    let mut edit = Edit {
        version: 1,
        date: day.date,
        revision: revision(view, stages),
        ..Default::default()
    };
    // Within primary(), STALE specifically means a completed record ends
    // after the local clock. Keep revision conflicts distinct for the editor.
    let current = primary(day, view).map_err(|e| if e == STALE { -34 } else { e })?;
    if let Some((i, s)) = current {
        let b = &view[HEADER + i * RECORD..][..RECORD];
        if s.end - s.start >= 86400 {
            return Err(INVALID);
        }
        edit.seconds = s.seconds;
        edit.to = (s.end - day.midnight) / 60;
        edit.from = ((s.start.wrapping_sub(day.midnight) as i32).rem_euclid(86400) / 60) as u32;
        (edit.deep, edit.rem) = stage_ratio(stages, s)?;
        read_measurements(&mut edit, b, 28);
    } else {
        edit.to = ((day.now - day.midnight) / 60).min(420);
        edit.from = (edit.to + 1440 - 420) % 1440;
        edit.deep = 28;
    }
    if cfg!(any(chaos_p65, chaos_n67)) {
        edit.hrv = u32::MAX;
    }
    Ok(edit)
}

pub(super) fn validate_sleep(day: Day, wanted: Edit, revision: u32) -> Result<(), i32> {
    if wanted.revision != revision || wanted.date != day.date {
        return Err(STALE);
    }
    let mask = wanted.changed;
    if cfg!(any(chaos_p65, chaos_n67)) && mask & HRV != 0 {
        return Err(-95);
    }
    if mask == 0
        || mask & !(RANGE | STAGES | PULSE | OXYGEN | BREATH | HRV) != 0
        || (mask & PULSE != 0 && wanted.pulse > 254)
        || (mask & OXYGEN != 0 && wanted.oxygen > 100)
        || (mask & BREATH != 0 && wanted.breathing > 254)
        || (mask & HRV != 0 && wanted.hrv > 65534)
    {
        return Err(-22);
    }
    Ok(())
}

pub(super) fn prepare_sleep(
    day: Day,
    wanted: Edit,
    view: &[u8],
    stages: &[u8],
    output: &mut [u8],
    detail: &mut [u8],
) -> Result<(usize, usize, bool), i32> {
    let current = read_sleep(day, view, stages)?;
    validate_sleep(day, wanted, current.revision)?;
    let mask = wanted.changed;
    let regenerate = current.seconds == 0 || mask & (RANGE | STAGES) != 0;
    let (n, m) = if regenerate {
        let plan = Interval::clock(day, wanted.from, wanted.to, wanted.deep, wanted.rem)?;
        write_session(day, plan, view, stages, output, detail)?
    } else {
        if output.len() < view.len() || detail.len() < stages.len() {
            return Err(-28);
        }
        output[..view.len()].copy_from_slice(view);
        detail[..stages.len()].copy_from_slice(stages);
        (view.len(), stages.len())
    };
    let (i, session) = primary(day, &output[..n])?.ok_or(INVALID)?;
    if regenerate
        && (session.seconds != ((wanted.to + 1440 - wanted.from) % 1440) * 60
            || session.end != day.midnight + wanted.to * 60)
    {
        return Err(-17);
    }
    let b = &mut output[HEADER + i * RECORD..][..RECORD];
    set_measurements(b, wanted, 28);
    Ok((n, m, regenerate))
}

pub(super) fn set_measurements(b: &mut [u8], wanted: Edit, hrv: usize) {
    let mask = wanted.changed;
    for (bit, offset, v) in [
        (PULSE, 16, wanted.pulse),
        (OXYGEN, 17, wanted.oxygen),
        (BREATH, 18, wanted.breathing),
    ] {
        if mask & bit != 0 {
            b[offset] = v as u8;
        }
    }
    if mask & HRV != 0 {
        b[hrv..hrv + 2].copy_from_slice(&(wanted.hrv as u16).to_le_bytes());
    }
}

pub(super) fn read_measurements(edit: &mut Edit, b: &[u8], hrv: usize) {
    edit.pulse = measurement(b[16]);
    edit.oxygen = measurement(b[17]);
    edit.breathing = measurement(b[18]);
    #[cfg(any(chaos_p65, chaos_n67))]
    if hrv == b.len() {
        return;
    }
    let hrv = u16_at(b, hrv);
    edit.hrv = if hrv == 65535 { 0 } else { hrv };
}
