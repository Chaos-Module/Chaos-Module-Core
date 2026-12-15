// SPDX-License-Identifier: Apache-2.0
//! V3 stores a fixed summary followed by that session's 12-byte stages.
//! No legacy sidecar participates in reads, revision checks or writes.
use super::{codec::*, details::*};

pub(super) const SUMMARY: usize = 352;
pub(super) const GROWTH: usize = SUMMARY + 3 * 12;
const HRV_MEAN: usize = 42;
const MAGIC: [u8; 4] = [0x55, 0x49, 3, 0x15];

#[derive(Clone, Copy)]
struct Record {
    start: usize,
    end: usize,
    session: Session,
}

fn visit(view: &[u8], mut f: impl FnMut(Record) -> Result<(), i32>) -> Result<(), i32> {
    if view.is_empty() {
        return Ok(());
    }
    if !(HEADER + SUMMARY..=MAX_VIEW).contains(&view.len())
        || view[..4] != MAGIC
        || half(view, 14) as usize != SUMMARY
    {
        return Err(INVALID);
    }
    let mut pos = HEADER;
    let mut count = 0;
    while pos < view.len() {
        let b = view.get(pos..pos + SUMMARY).ok_or(INVALID)?;
        let begin = pos;
        pos += SUMMARY;
        count += 1;
        // The system analyzer does not consume a tail for an inactive slot.
        if b[20] & 128 == 0 {
            continue;
        }
        let session = interval(b);
        let stages = usize::from(half(b, 30));
        if stages > 120
            || session.end <= session.start
            || session.seconds == 0
            || session.seconds > session.end - session.start
            || !(-48..=56).contains(&(b[19] as i8))
            || b[340] > 144
        {
            return Err(INVALID);
        }
        let end = pos + 12 * stages;
        let mut last = session.start;
        for stage in view.get(pos..end).ok_or(INVALID)?.chunks_exact(12) {
            let (from, to) = (u32_at(stage, 4), u32_at(stage, 8));
            if u32_at(stage, 0) > 3 || from < last || to <= from || to > session.end {
                return Err(INVALID);
            }
            last = to;
        }
        f(Record {
            start: begin,
            end,
            session,
        })?;
        pos = end;
    }
    if count != u32_at(view, 16) {
        return Err(INVALID);
    }
    Ok(())
}

fn primary(day: Day, view: &[u8]) -> Result<Option<Record>, i32> {
    let mut best: Option<Record> = None;
    visit(view, |r| {
        let s = r.session;
        if u32_at(view, r.start) == day.date && day.contains(s.end) {
            if s.end > day.now {
                return Err(STALE);
            }
            if s.end - s.start >= 86400 {
                return Err(INVALID);
            }
            if best.is_none_or(|old| s.seconds >= old.session.seconds) {
                best = Some(r);
            }
        }
        Ok(())
    })?;
    Ok(best)
}

pub(super) fn read(day: Day, view: &[u8]) -> Result<Edit, i32> {
    let mut result = Edit {
        version: 1,
        date: day.date,
        revision: revision(view, &[]),
        ..Edit::default()
    };
    if let Some(r) = primary(day, view)? {
        let s = r.session;
        let b = &view[r.start..r.end];
        result.seconds = s.seconds;
        result.from = ((s.start.wrapping_sub(day.midnight) as i32).rem_euclid(86400) / 60) as u32;
        result.to = (s.end - day.midnight) / 60;
        read_measurements(&mut result, b, HRV_MEAN);
        let mut durations = [0u32; 4];
        for stage in b[SUMMARY..].chunks_exact(12) {
            durations[stage[0] as usize] += u32_at(stage, 8) - u32_at(stage, 4);
        }
        let asleep = durations[1] + durations[2] + durations[3];
        if asleep != 0 {
            let ratio = |n: u32| (n * 100 + asleep / 2) / asleep;
            result.deep = ratio(durations[2]);
            result.rem = ratio(durations[3]).min(100 - result.deep);
        }
    } else {
        result.to = ((day.now - day.midnight) / 60).min(420);
        result.from = (result.to + 1440 - 420) % 1440;
        result.deep = 28;
    }
    Ok(result)
}

pub(super) fn prepare(day: Day, view: &[u8], wanted: Edit, out: &mut [u8]) -> Result<usize, i32> {
    let old = primary(day, view)?;
    validate_sleep(day, wanted, revision(view, &[]))?;
    if let Some(r) = old.filter(|_| wanted.changed & (RANGE | STAGES) == 0) {
        let data = out.get_mut(..view.len()).ok_or(-28)?;
        data.copy_from_slice(view);
        set_measurements(&mut data[r.start..r.end], wanted, HRV_MEAN);
        return Ok(data.len());
    }
    let plan = Interval::clock(day, wanted.from, wanted.to, wanted.deep, wanted.rem)?;
    replace(day, view, old, plan, wanted, out)
}

pub(super) fn hours(
    day: Day,
    view: &[u8],
    before: u32,
    value: u32,
    deep: u32,
    out: &mut [u8],
) -> Result<usize, i32> {
    if !(1..=12).contains(&value) || deep > 100 || !day.contains(day.now) {
        return Err(-22);
    }
    let old = primary(day, view)?;
    if old.map_or(0, |r| r.session.seconds) != before {
        return Err(STALE);
    }
    let end = old.map_or_else(
        || day.now.min(day.midnight.saturating_add(7 * 3600)),
        |r| r.session.end,
    );
    let start = end.checked_sub(value * 3600).ok_or(-22)?;
    replace(
        day,
        view,
        old,
        Interval {
            start,
            end,
            deep,
            rem: 0,
        },
        Edit::default(),
        out,
    )
}

fn replace(
    day: Day,
    view: &[u8],
    old: Option<Record>,
    plan: Interval,
    wanted: Edit,
    out: &mut [u8],
) -> Result<usize, i32> {
    let start = old.map_or(view.len().max(HEADER), |r| r.start);
    let end = old.map_or(view.len(), |r| r.end);
    visit(view, |r| {
        if r.start != start && plan.start < r.session.end && r.session.start < plan.end {
            return Err(-17);
        }
        Ok(())
    })?;
    let stages = plan.stages();
    let count = stages.iter().filter(|(_, a, b)| a < b).count();
    let next = start + SUMMARY + 12 * count;
    let size = next + (view.len() - end);
    if size > MAX_VIEW || size > out.len() {
        return Err(-28);
    }
    let data = &mut out[..size];
    data[..next].fill(0);
    if view.is_empty() {
        data[..4].copy_from_slice(&MAGIC);
        put(data, 4, day.now);
        put(data, 8, day.midnight);
        data[14..16].copy_from_slice(&(SUMMARY as u16).to_le_bytes());
    } else {
        let copy = start + if old.is_some() { SUMMARY } else { 0 };
        data[..copy].copy_from_slice(&view[..copy]);
    }
    if old.is_none() {
        let n = u32_at(data, 16);
        put(data, 16, n + 1);
    }
    data[next..].copy_from_slice(&view[end..]);
    let b = &mut data[start..next];
    put(b, 0, day.date);
    put(b, 4, plan.end - plan.start);
    put(b, 8, plan.start);
    put(b, 12, plan.end);
    b[19] = day.zone as u8;
    b[20] |= 128;
    // Preserve measured baselines and samples. A stored bed time is relative
    // to sleep onset by the latency field, in minutes.
    if b[20] & 64 != 0 && u32_at(b, 24) != 0 {
        let bed = plan
            .start
            .checked_sub(60 * u32::from(half(b, 28)))
            .ok_or(INVALID)?;
        put(b, 24, bed);
    }
    b[30..41].fill(0);
    b[30..32].copy_from_slice(&(count as u16).to_le_bytes());
    let mut at = SUMMARY;
    for (kind, from, to) in stages {
        if from == to {
            continue;
        }
        let off = 32 + 2 * usize::from(kind);
        b[off..off + 2].copy_from_slice(&(((to - from) / 60) as u16).to_le_bytes());
        put(b, at, u32::from(kind));
        put(b, at + 4, from);
        put(b, at + 8, to);
        at += 12;
    }
    set_measurements(b, wanted, HRV_MEAN);
    if primary(day, data)?.is_none_or(|r| r.start != start) {
        return Err(-17);
    }
    Ok(size)
}
