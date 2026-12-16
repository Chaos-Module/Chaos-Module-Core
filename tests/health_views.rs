// SPDX-License-Identifier: Apache-2.0
#[path = "../core/src/platform/p67_health/codec.rs"]
mod codec;
use codec::*;
#[path = "../core/src/platform/p67_health/details.rs"]
mod details;
#[path = "../core/src/platform/p67_health/vitality.rs"]
mod vitality;

const DAY: Day = Day {
    date: 20261212,
    midnight: 1797004800,
    now: 1797008400,
    zone: 32,
};
fn session(day: Day, h: u32, p: u32, v: &[u8], s: &[u8]) -> Result<(Vec<u8>, Vec<u8>), i32> {
    let mut view = vec![0xa5; MAX_VIEW];
    let mut detail = vec![0xa5; MAX_STAGE];
    let (a, b) = make_sleep(day, h, p, v, s, &mut view, &mut detail)?;
    view.truncate(a);
    detail.truncate(b);
    Ok((view, detail))
}
#[test]
fn schemas_include_unaligned_values_lf_and_day_boundary() {
    let mut d = [0; DAILY];
    let mut a = [0; ALL_DAY];
    let mut v = [0; VIGOR];
    for (b, tag) in d.chunks_exact_mut(5).zip((1..=36).chain(60..=71)) {
        b[0] = tag;
    }
    a[0] = 1;
    for (b, tag) in a[9..].chunks_exact_mut(5).zip(2..=10) {
        b[0] = tag;
    }
    d[1..5].copy_from_slice(&DAY.now.to_le_bytes());
    a[1..9].copy_from_slice(&(u64::from(DAY.now) * 1_000_000).to_le_bytes());
    v[2..4].copy_from_slice(&[1, 11]);
    v[8..12].copy_from_slice(&DAY.midnight.to_le_bytes());
    v[14..16].copy_from_slice(&364u16.to_le_bytes());
    for (buf, at, n) in [
        (&mut d[..], 76, 212u32),
        (&mut a[..], 10, 314),
        (&mut v[..], 24, 58),
    ] {
        buf[at..at + 4].copy_from_slice(&n.to_le_bytes());
    }
    assert_eq!(step_fields(DAY, [&d, &a, &v]), Ok([212, 314, 58]));
    assert!(DAY
        .path(&mut [0; 64], false)
        .ends_with(b"20261212_vigor_v1\n\0"));
    assert!(DAY
        .path(&mut [0; 64], true)
        .ends_with(b"20261212_stage_for_ui\0"));
    assert_eq!(step_fields(DAY, [&d[..239], &a, &v]), Err(INVALID));
    d[230] = 0;
    assert_eq!(step_fields(DAY, [&d, &a, &v]), Err(INVALID));
    d[230] = 70;
    a[1..9].fill(0);
    assert_eq!(step_fields(DAY, [&d, &a, &v]), Err(STALE));
}
#[test]
fn seconds_in_history_minutes_in_detail_and_zero_length_stages_omitted() {
    for p in [0, 25, 28, 100] {
        let (v, d) = session(DAY, 7, p, &[], &[]).unwrap();
        let (_, s) = primary(DAY, &v).unwrap().unwrap();
        assert_eq!(
            s,
            Session {
                end: DAY.now,
                start: DAY.now - 7 * 3600,
                seconds: 25200
            }
        );
        assert_eq!(v.len(), 1216);
        assert_eq!(d.len(), 1489);
        assert_eq!(d[0], 0);
        assert_eq!(u32_at(&d, 1441), if p == 0 || p == 100 { 1 } else { 2 });
        assert_eq!(u16::from_le_bytes([d[1445], d[1446]]), 420);
        assert_eq!(u32_at(&d, 1449), s.start);
        assert_eq!(u32_at(&d, 1457), s.end);
        if p == 25 {
            assert_eq!((d[1], d[13]), (1, 2));
            assert_eq!(u32_at(&d, 17), DAY.now - 105 * 60);
        }
        if p == 100 {
            assert_eq!(d[1], 2);
        }
    }
}
#[test]
fn replace_a_single_session_preserving_other_days_and_naps() {
    let day = Day {
        now: DAY.now + 12 * 3600,
        ..DAY
    };
    let (mut v, mut d) = session(day, 10, 50, &[], &[]).unwrap();
    assert_eq!(u32_at(&v, HEADER + 12), day.midnight + 7 * 3600);
    v[HEADER + 92] = 0xbb;
    let mut nap = v[HEADER..].to_vec();
    nap[4..8].copy_from_slice(&1800u32.to_le_bytes());
    nap[8..12].copy_from_slice(&(day.now - 1800).to_le_bytes());
    nap[12..16].copy_from_slice(&day.now.to_le_bytes());
    v.extend_from_slice(&nap);
    let mut historic = nap.clone();
    historic[0..4].copy_from_slice(&20261210u32.to_le_bytes());
    for i in [8, 12] {
        let t = u32_at(&historic, i) - 2 * 86400;
        historic[i..i + 4].copy_from_slice(&t.to_le_bytes());
    }
    v.extend_from_slice(&historic);
    let mut other = vec![0u8; STAGE];
    other[1448..1452].copy_from_slice(&(day.now - 1800).to_le_bytes());
    other[1456..1460].copy_from_slice(&day.now.to_le_bytes());
    d.extend_from_slice(&other);
    d[0] = 1;
    let (result, detail) = session(day, 12, 20, &v, &d).unwrap();
    assert_eq!(&result[HEADER + RECORD..], &v[HEADER + RECORD..]);
    assert_eq!(result[HEADER + 92], 0xbb);
    assert_eq!(&detail[1 + STAGE..], &other);
    assert_eq!(primary(day, &result).unwrap().unwrap().1.seconds, 43200);
}
#[test]
fn reject_corruption_overlap_duplicates_limits_and_future_sessions() {
    let (mut v, d) = session(DAY, 7, 25, &[], &[]).unwrap();
    assert_eq!(session(DAY, 13, 20, &v, &d), Err(-22));
    assert_eq!(session(DAY, 8, 101, &v, &d), Err(-22));
    assert_eq!(session(DAY, 7, 25, &v[..v.len() - 1], &d), Err(INVALID));
    assert_eq!(session(DAY, 7, 25, &v, &d[1..]), Err(INVALID));
    assert_eq!(
        session(
            Day {
                now: DAY.now - 1,
                ..DAY
            },
            7,
            25,
            &v,
            &d
        ),
        Err(STALE)
    );
    // A form can distinguish a clock behind the recording from a revision
    // conflict. The legacy whole-hour command keeps its original error.
    let early = Day { now: DAY.now - 1, ..DAY };
    assert_eq!(details::read_sleep(early, &v, &d).err(), Some(-34));
    assert!(details::read_sleep(DAY, &v, &d).is_ok());
    let mut duplicate = d.clone();
    duplicate.extend_from_slice(&d[1..]);
    duplicate[0] = 1;
    assert_eq!(session(DAY, 7, 25, &v, &duplicate), Err(INVALID));
    v.extend_from_within(HEADER..);
    assert_eq!(session(DAY, 7, 25, &v, &d), Err(-17));
    v.resize(MAX_VIEW, 0);
    v[HEADER..].fill(0);
    assert_eq!(session(DAY, 7, 25, &v, &[]), Err(-28));
}

#[test]
fn clock_intervals_are_completed_local_minutes_even_across_midnight() {
    let p = Interval::clock(DAY, 23 * 60 + 47, 48, 25, 20).unwrap();
    assert_eq!(
        (p.start, p.end),
        (DAY.midnight - 13 * 60, DAY.midnight + 48 * 60)
    );
    for (a, b, deep, rem, e) in [
        (0, 61, 25, 0, -34),
        (54, 54, 25, 0, -22),
        (1440, 0, 25, 0, -22),
        (20, 45, 81, 20, -22),
        (0, 54, 0, u32::MAX, -22),
    ] {
        assert_eq!(Interval::clock(DAY, a, b, deep, rem), Err(e));
    }
    let mut view = vec![0; MAX_VIEW];
    let mut detail = vec![0; MAX_STAGE];
    let (n, m) = write_session(DAY, p, &[], &[], &mut view, &mut detail).unwrap();
    let (_, main) = primary(DAY, &view[..n]).unwrap().unwrap();
    assert_eq!(main.seconds, 61 * 60);
    assert_eq!(m, 1 + STAGE);
    assert_eq!(detail[1], 1);
    assert_eq!(detail[13], 2);
    assert_eq!(detail[25], 3);
    assert_eq!(u32_at(&detail, 21) - u32_at(&detail, 17), 15 * 60);
    assert_eq!(u32_at(&detail, 33) - u32_at(&detail, 29), 12 * 60);
    assert_eq!(u32_at(&detail, 33), p.end);
    for minutes in [1, 2, 3, 59, 60, 61, 719, 1439] {
        for deep in 0..=100 {
            let rem = 100 - deep;
            let p = Interval::clock(DAY, 1440 - minutes, 0, deep, rem).unwrap();
            write_session(DAY, p, &[], &[], &mut view, &mut detail).unwrap();
            let mut end = p.start;
            for i in 0..u32_at(&detail, 1441) as usize {
                assert_eq!(u32_at(&detail, 5 + i * 12), end);
                let next = u32_at(&detail, 9 + i * 12);
                assert!(next > end);
                end = next;
            }
            assert_eq!(end, p.end);
        }
    }
}

#[test]
fn sleep_form_reads_original_values_and_preserves_unedited_series() {
    use details::*;
    let mut edit = read_sleep(DAY, &[], &[]).unwrap();
    edit.from = 17 * 60 + 5;
    edit.to = 55;
    edit.deep = 25;
    edit.rem = 20;
    edit.pulse = 63;
    edit.oxygen = 97;
    edit.breathing = 16;
    edit.hrv = 49;
    edit.changed = RANGE | STAGES | PULSE | OXYGEN | BREATH | HRV;
    let mut h = vec![0; MAX_VIEW];
    let mut d = vec![0; MAX_STAGE];
    let (n, m, updated) = prepare_sleep(DAY, edit, &[], &[], &mut h, &mut d).unwrap();
    assert!(updated);
    let (mut hist, stages) = (h[..n].to_owned(), d[..m].to_owned());
    hist[HEADER + 36..HEADER + 70].fill(0x36);
    let mut current = read_sleep(DAY, &hist, &stages).unwrap();
    assert_eq!(
        (current.seconds, current.from, current.to),
        (470 * 60, 1025, 55)
    );
    assert_eq!(
        (current.deep, current.rem, current.breathing, current.hrv),
        (25, 20, 16, 49)
    );
    assert_eq!((current.pulse, current.oxygen), (63, 97));
    current.changed = HRV;
    current.hrv = 321;
    assert_eq!(
        prepare_sleep(DAY, current, &hist, &stages, &mut h, &mut d),
        Ok((n, m, false))
    );
    assert_eq!(&d[..m], &stages);
    hist[HEADER + 28..HEADER + 30].copy_from_slice(&321u16.to_le_bytes());
    assert_eq!(&h[..n], &hist);
    assert_eq!(
        prepare_sleep(DAY, current, &hist, &stages, &mut h, &mut d),
        Err(STALE)
    );
    current.revision = revision(&hist, &stages);
    for (bit, limit) in [
        (BREATH, 255),
        (HRV, 65535),
        (PULSE, 255),
        (OXYGEN, 101),
        (CALORIES, 0),
        (INTENSITY, 0),
        (STAND, 0),
    ] {
        let invalid = Edit {
            changed: bit,
            pulse: limit,
            oxygen: limit,
            breathing: limit,
            hrv: limit,
            ..current
        };
        assert_eq!(
            prepare_sleep(DAY, invalid, &hist, &stages, &mut h, &mut d),
            Err(-22)
        );
    }
}

#[test]
fn activity_edits_preserve_half_hour_flags_and_unfinished_minute() {
    use details::*;
    use vitality::*;
    let mut v = [0; VIGOR];
    v[2..4].copy_from_slice(&[1, 11]);
    v[8..12].copy_from_slice(&DAY.now.to_le_bytes());
    v[14..16].copy_from_slice(&364u16.to_le_bytes());
    let p = &mut v[HEADER..];
    p[4..8].copy_from_slice(&402u32.to_le_bytes());
    p[8..12].copy_from_slice(&[37, 0, 8, 48]);
    p[0x146] = 21;
    p[0x14a] = 1;
    let s = read_file(DAY, &v).unwrap();
    let mut a = s.snapshot(DAY);
    assert_eq!((a.calories, a.intensity, a.standing), (423, 37, 9));
    a.changed = CALORIES | INTENSITY | STAND;
    a.calories = 550;
    a.intensity = 275;
    a.standing = 15;
    let replacement = s.next(DAY, a).unwrap();
    assert_eq!(
        replacement.stored(48 << 24),
        [529, (48 << 24) | (14 << 16) | 275]
    );
    assert_eq!(replacement.owner(), [550f32.to_bits(), (15 << 16) | 275]);
    assert_eq!(replacement.next(DAY, a), Err(STALE));
    assert_eq!(s.next(DAY, Edit { standing: 0, ..a }), Err(-16));
    assert_eq!(s.next(DAY, Edit { calories: 20, ..a }), Err(-16));
    assert_eq!(
        s.next(
            DAY,
            Edit {
                intensity: 1441,
                ..a
            }
        ),
        Err(-22)
    );
    assert_eq!(s.next(DAY, Edit { standing: 25, ..a }), Err(-22));
    assert_eq!(
        s.next(
            DAY,
            Edit {
                calories: 100000,
                ..a
            }
        ),
        Err(-22)
    );
    v[HEADER + 0x12c + 23] = 1;
    assert_eq!(read_file(DAY, &v).unwrap().hours, 8);
    v[HEADER + 11] = 49;
    assert_eq!(read_file(DAY, &v), Err(INVALID));
    v[HEADER + 11] = 0;
    let s = read_file(DAY, &v).unwrap();
    assert_eq!((s.kcal, s.hours), (402, 8));
    for k in 0..=99999 {
        assert_eq!(Totals { kcal: k, ..s }.owner()[0], (k as f32).to_bits());
    }
}
