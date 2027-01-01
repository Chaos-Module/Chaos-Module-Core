//! Target-specific fitness views. No file or firmware pointers are accepted here.
pub(super) const HEADER: usize = 24;
// P65 SleepAnalyze reads a short v1 summary and a timeline without the
// later auxiliary tail. The stage array and its clock offsets are shared.
const SLEEP_VERSION: u8 = if cfg!(any(chaos_p65, chaos_n67)) { 1 } else { 2 };
pub(super) const RECORD: usize = if cfg!(any(chaos_p65, chaos_n67)) { 28 } else { 1192 };
pub(super) const STAGE: usize = if cfg!(any(chaos_p65, chaos_n67)) { 1464 } else { 1488 };
#[cfg(not(chaos_p67_v4))]
pub(super) const MAX_VIEW: usize = HEADER + RECORD * 150;
// SleepAnalyze rejects sizes outside 25..=0xf5b8 before allocation.
#[cfg(chaos_p67_v4)]
pub(super) const MAX_VIEW: usize = 0xf5b8;
pub(super) const MAX_STAGE: usize = 1 + STAGE * 6;
// These values are attested by each firmware's serializers and view reader.
#[cfg(chaos_p67_v4)]
mod format {
    pub const DAILY_LAST: u8 = 73;
    pub const ALL_TAGS: &[u8] = &[2, 4, 5, 6, 10];
    pub const VIGOR_SIZE: usize = 520;
    pub const VIGOR_VERSION: u8 = 3;
    pub const VIGOR_SUFFIX: &[u8] = b"_vigor_v3\0";
    pub const COUNTS: usize = 0x10;
    pub const HOUR_FLAGS: usize = 0x134;
    pub const DELTA: usize = 0x1dc;
}
#[cfg(not(chaos_p67_v4))]
mod format {
    pub const DAILY_LAST: u8 = 71;
    pub const ALL_TAGS: &[u8] = &[2, 3, 4, 5, 6, 7, 8, 9, 10];
    pub const VIGOR_SIZE: usize = if cfg!(any(chaos_p65, chaos_n67)) { 380 } else { 364 };
    pub const VIGOR_VERSION: u8 = 1;
    // The LF is part of both v1 filenames.
    pub const VIGOR_SUFFIX: &[u8] = b"_vigor_v1\n\0";
    // .190 stores a 16-byte prefix *inside* the v1 record. The 24-byte
    // file header is unchanged. Leave all non-total bytes intact.
    pub const COUNTS: usize = if cfg!(chaos_n67) { 0x18 } else { 8 };
    pub const HOUR_FLAGS: usize = COUNTS + 0x124;
    pub const DELTA: usize = COUNTS + 0x13c;
}
pub(super) use format::*;
pub(super) const DAILY: usize = (36 + DAILY_LAST as usize - 59) * 5;
pub(super) const ALL_DAY: usize = 9 + ALL_TAGS.len() * 5;
pub(super) const VIGOR: usize = HEADER + VIGOR_SIZE;
pub(super) const VIGOR_BASE: usize = if cfg!(chaos_n67) { 16 } else { 0 };
pub(super) const STEP_FIELDS: [usize; 3] = [15 * 5 + 1, 10, HEADER + VIGOR_BASE];
pub(super) const INVALID: i32 = -74;
pub(super) const STALE: i32 = -116;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Day {
    pub date: u32,
    pub midnight: u32,
    pub now: u32,
    pub zone: i8,
}

impl Day {
    pub fn contains(self, time: u32) -> bool {
        time >= self.midnight && time - self.midnight < 86_400
    }
    pub fn path<'a>(self, out: &'a mut [u8; 64], sleep: bool) -> &'a [u8] {
        let (prefix, suffix) = if sleep {
            (
                b"/data/fitness/view/sleep/".as_slice(),
                b"_stage_for_ui\0".as_slice(),
            )
        } else {
            (b"/data/fitness/view/vigor/".as_slice(), VIGOR_SUFFIX)
        };
        let start = prefix.len();
        let end = start + 8;
        out[..start].copy_from_slice(prefix);
        let mut date = self.date;
        for c in out[start..end].iter_mut().rev() {
            *c = b'0' + (date % 10) as u8;
            date /= 10;
        }
        out[end..end + suffix.len()].copy_from_slice(suffix);
        &out[..end + suffix.len()]
    }
}

pub(super) fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}
pub(super) fn put(b: &mut [u8], i: usize, value: u32) {
    b[i..i + 4].copy_from_slice(&value.to_le_bytes());
}
pub(super) fn half(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

/// Validate complete ordered tag sets, including the unaligned 64-bit clock.
/// Never infer an offset from a plausible value.
pub(super) fn step_fields(day: Day, files: [&[u8]; 3]) -> Result<[u32; 3], i32> {
    let [daily, all, vigor] = files;
    if daily.len() != DAILY
        || all.len() != ALL_DAY
        || vigor.len() != VIGOR
        || daily
            .chunks_exact(5)
            .zip((1..=36).chain(60..=DAILY_LAST))
            .any(|(b, tag)| b[0] != tag)
        || all[0] != 1
        || all[9..]
            .chunks_exact(5)
            .zip(ALL_TAGS.iter().copied())
            .any(|(b, tag)| b[0] != tag)
        || vigor[2..4] != [VIGOR_VERSION, 11]
        || usize::from(half(vigor, 14)) != VIGOR_SIZE
        || vigor[HEADER + COUNTS + 3] > 48
    {
        return Err(INVALID);
    }
    let micros = u64::from(u32_at(all, 1)) | (u64::from(u32_at(all, 5)) << 32);
    let start = u64::from(day.midnight) * 1_000_000;
    if !day.contains(u32_at(daily, 1))
        || !(start..start + 86_400_000_000).contains(&micros)
        || !day.contains(u32_at(vigor, 8))
    {
        return Err(STALE);
    }
    Ok(core::array::from_fn(|i| u32_at(files[i], STEP_FIELDS[i])))
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Session {
    pub start: u32,
    pub end: u32,
    pub seconds: u32,
}
impl Session {
    pub(super) fn matches(self, stage: &[u8]) -> bool {
        u32_at(stage, 1448) == self.start
            && u32_at(stage, 1456) == self.end
            && u32_at(stage, 1452) == 0
            && u32_at(stage, 1460) == 0
    }
}
pub(super) fn interval(b: &[u8]) -> Session {
    Session {
        start: u32_at(b, 8),
        end: u32_at(b, 12),
        seconds: u32_at(b, 4),
    }
}

/// Select the longest completed session ending on this local date. Other
/// sessions and their auxiliary measurements stay byte-for-byte intact.
pub(super) fn primary(day: Day, view: &[u8]) -> Result<Option<(usize, Session)>, i32> {
    if view.is_empty() {
        return Ok(None);
    }
    if !(HEADER..=MAX_VIEW).contains(&view.len())
        || (view.len() - HEADER) % RECORD != 0
        || view[..4] != [0x55, 0x49, SLEEP_VERSION, 0x15]
        || half(view, 14) != RECORD as u16
    {
        return Err(INVALID);
    }
    let mut best: Option<(usize, Session)> = None;
    for (idx, b) in view[HEADER..].chunks_exact(RECORD).enumerate() {
        if b[20] & 128 == 0 {
            continue;
        }
        let s = interval(b);
        if s.end <= s.start
            || s.seconds == 0
            || s.seconds > s.end - s.start
            || !(-48..=56).contains(&(b[19] as i8))
        {
            return Err(INVALID);
        }
        if u32_at(b, 0) == day.date && day.contains(s.end) {
            if s.end > day.now {
                return Err(STALE);
            }
            if best.is_none_or(|(_, old)| s.seconds >= old.seconds) {
                best = Some((idx, s));
            }
        }
    }
    Ok(best)
}

/// Input and output are separate buffers, so a failed preparation cannot
/// damage either the original file or the rollback copy.
pub(super) fn make_sleep(
    day: Day,
    hours: u32,
    percent: u32,
    view: &[u8],
    stages: &[u8],
    output: &mut [u8],
    detail: &mut [u8],
) -> Result<(usize, usize), i32> {
    if !(1..=12).contains(&hours) || percent > 100 || !day.contains(day.now) {
        return Err(-22);
    }
    let old = primary(day, view)?;
    let end = old.map_or_else(
        || day.now.min(day.midnight.saturating_add(7 * 3600)),
        |(_, s)| s.end,
    );
    let start = end.checked_sub(hours * 3600).ok_or(-22)?;
    write_session(
        day,
        Interval {
            start,
            end,
            deep: percent,
            rem: 0,
        },
        view,
        stages,
        output,
        detail,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Interval {
    pub start: u32,
    pub end: u32,
    pub deep: u32,
    pub rem: u32,
}
impl Interval {
    pub fn clock(day: Day, from: u32, to: u32, deep: u32, rem: u32) -> Result<Self, i32> {
        if from >= 1440 || to >= 1440 || from == to || deep > 100 || rem > 100 - deep {
            return Err(-22);
        }
        let end = day.midnight.checked_add(to * 60).ok_or(-22)?;
        if !day.contains(day.now) || end > day.now {
            return Err(-34);
        }
        let start = end
            .checked_sub(((to + 1440 - from) % 1440) * 60)
            .ok_or(-22)?;
        Ok(Self {
            start,
            end,
            deep,
            rem,
        })
    }
    /// The caller has validated the interval and percentages.
    pub fn stages(self) -> [(u8, u32, u32); 3] {
        let Self {
            start,
            end,
            deep,
            rem,
        } = self;
        let minutes = (end - start) / 60;
        // Round stage lengths in minutes. Clamp the final fraction so that
        // two half-minute ties can never consume an extra minute.
        let deep_minutes = (minutes * deep + 50) / 100;
        let rem_minutes = ((minutes * rem + 50) / 100).min(minutes - deep_minutes);
        let rem_start = end - rem_minutes * 60;
        let deep_start = rem_start - deep_minutes * 60;
        [
            (1, start, deep_start),
            (2, deep_start, rem_start),
            (3, rem_start, end),
        ]
    }
}

pub(super) fn write_session(
    day: Day,
    plan: Interval,
    view: &[u8],
    stages: &[u8],
    output: &mut [u8],
    detail: &mut [u8],
) -> Result<(usize, usize), i32> {
    let Interval {
        start,
        end,
        deep,
        rem,
    } = plan;
    let seconds = end.checked_sub(start).ok_or(-22)?;
    if !(60..86400).contains(&seconds)
        || seconds % 60 != 0
        || !day.contains(end)
        || end > day.now
        || deep > 100
        || rem > 100 - deep
    {
        return Err(-22);
    }
    let old = primary(day, view)?;
    let n = view.len().saturating_sub(HEADER) / RECORD;
    let index = old.map_or(n, |(i, _)| i);
    let count = n + usize::from(index == n);
    let size = HEADER + count * RECORD;
    if size > MAX_VIEW || output.len() < size {
        return Err(-28);
    }
    if !view.is_empty() {
        for (i, b) in view[HEADER..].chunks_exact(RECORD).enumerate() {
            let s = interval(b);
            if i != index && b[20] & 128 != 0 && start < s.end && s.start < end {
                return Err(-17);
            }
        }
    }
    let mut k = None;
    let mut ns = 0;
    if !stages.is_empty() {
        ns = usize::from(stages[0]) + 1;
        if ns > 6 || stages.len() != 1 + STAGE * ns {
            return Err(INVALID);
        }
        for (i, b) in stages[1..].chunks_exact(STAGE).enumerate() {
            if u32_at(b, 1440) > 120 {
                return Err(INVALID);
            }
            if old.is_some_and(|(_, s)| s.matches(b)) {
                if k.replace(i).is_some() {
                    return Err(INVALID);
                }
            } else if u32_at(b, 1448) < end && start < u32_at(b, 1456) {
                return Err(-17);
            }
        }
    }
    let sn = ns + usize::from(k.is_none());
    let total = 1 + STAGE * sn;
    if total > MAX_STAGE || detail.len() < total {
        return Err(-28);
    }
    output[..size].fill(0);
    output[..view.len()].copy_from_slice(view);
    if view.is_empty() {
        output[..4].copy_from_slice(&[0x55, 0x49, SLEEP_VERSION, 0x15]);
        output[4..8].fill(255);
        output[14..16].copy_from_slice(&(RECORD as u16).to_le_bytes());
    }
    put(output, 8, day.midnight);
    put(output, 16, count as u32);
    let off = HEADER + index * RECORD;
    let b = &mut output[off..off + RECORD];
    put(b, 0, day.date);
    put(b, 4, seconds);
    put(b, 8, start);
    put(b, 12, end);
    b[19] = day.zone as u8;
    b[20] |= 128;
    // Auxiliary readings are separate, explicit edits. Leave them alone here.
    if cfg!(any(chaos_p65, chaos_n67)) {
        // Packed v1 bed minutes, latency, efficiency. A newly generated
        // timeline has no awake time. Preserve the two reserved bytes.
        b[21..23].copy_from_slice(&((seconds / 60) as u16).to_le_bytes());
        b[23..25].fill(0);
        b[25] = 100;
    } else if old.is_none() {
        put(b, 24, 100);
    }
    detail[..total].fill(0);
    detail[..stages.len()].copy_from_slice(stages);
    detail[0] = (sn - 1) as u8;
    let offset = 1 + k.unwrap_or(ns) * STAGE;
    let b = &mut detail[offset..offset + STAGE];
    b.fill(0);
    let minutes = seconds / 60;
    let mut count = 0;
    for (kind, from, to) in plan.stages() {
        if from == to {
            continue;
        }
        b[count * 12] = kind;
        put(b, count * 12 + 4, from);
        put(b, count * 12 + 8, to);
        count += 1;
    }
    put(b, 1440, count as u32);
    b[1444..1446].copy_from_slice(&(minutes as u16).to_le_bytes());
    b[1447] = 1;
    put(b, 1448, start);
    put(b, 1456, end);
    Ok((size, total))
}
