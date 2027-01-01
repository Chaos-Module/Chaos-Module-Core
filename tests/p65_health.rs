// SPDX-License-Identifier: Apache-2.0
//! Synthetic v1 local views. Build with --cfg chaos_p65 or --cfg chaos_n67.
#![allow(dead_code)]
#[path = "../core/src/platform/p67_health/codec.rs"]
mod codec;
#[path = "../core/src/platform/p67_health/details.rs"]
mod details;
#[path = "../core/src/platform/p67_health/vitality.rs"]
mod vitality;
use codec::*;
use details::*;
const DAY: Day = Day {
    date: 20261212,
    midnight: 1797004800,
    now: 1797048000,
    zone: 32,
};
#[cfg(chaos_n67)]
#[test]
fn n67_vigor_addresses_match_190_reader() {
    assert_eq!((HEADER + VIGOR_BASE, HEADER + COUNTS, HEADER + HOUR_FLAGS, HEADER + DELTA),
               (40, 48, 340, 364));
}
#[test]
fn short_history_and_stages_never_alias_a_neighbour() {
    assert_eq!((MAX_VIEW, MAX_STAGE, VIGOR), (4224, 8785, 404));
    let mut history = vec![0; MAX_VIEW];
    let mut stages = vec![0; MAX_STAGE];
    let mut first = read_sleep(DAY, &[], &[]).unwrap();
    assert_eq!(first.hrv, u32::MAX);
    first.changed = RANGE | STAGES | BREATH | OXYGEN | PULSE;
    first.from = 23 * 60 + 45;
    first.to = 6 * 60 + 15;
    first.deep = 30;
    first.rem = 15;
    first.breathing = 15;
    first.pulse = 62;
    first.oxygen = 98;
    let (n, m, _) = prepare_sleep(DAY, first, &[], &[], &mut history, &mut stages).unwrap();
    assert_eq!((n, m), (52, 1465));
    assert_eq!(&history[..4], b"UI\x01\x15");
    assert_eq!(
        &history[40..52],
        &[62, 98, 15, 32, 128, 134, 1, 0, 0, 100, 0, 0]
    );
    let mut wanted = read_sleep(DAY, &history[..n], &stages[..m]).unwrap();
    assert_eq!(
        (wanted.deep, wanted.rem, wanted.seconds, wanted.hrv),
        (30, 15, 23400, u32::MAX)
    );
    let mut out = vec![0; MAX_VIEW];
    let mut detail = vec![0; MAX_STAGE];
    wanted.changed = HRV;
    assert_eq!(
        prepare_sleep(
            DAY,
            wanted,
            &history[..n],
            &stages[..m],
            &mut out,
            &mut detail
        ),
        Err(-95)
    );
    history[n..n + 28].fill(0x5a);
    codec::put(&mut history, 16, 2);
    assert_eq!(
        prepare_sleep(
            DAY,
            wanted,
            &history[..n + 28],
            &stages[..m],
            &mut out,
            &mut detail
        ),
        Err(STALE)
    );
    wanted.revision = revision(&history[..n + 28], &stages[..m]);
    wanted.changed = BREATH;
    wanted.breathing = 14;
    prepare_sleep(
        DAY,
        wanted,
        &history[..n + 28],
        &stages[..m],
        &mut out,
        &mut detail,
    )
    .unwrap();
    history[42] = 14;
    assert_eq!(out, history);
    assert_eq!(detail, stages);
    assert_eq!(
        read_sleep(DAY, &history[..n], &stages[..1489]),
        Err(INVALID)
    );
    history[2] = 2;
    assert_eq!(read_sleep(DAY, &history[..n], &stages[..m]), Err(INVALID));
}
#[test]
fn pending_stand_only_applies_when_active() {
    use vitality::Totals;
    for (slot, standing, hour, kcal, expected) in [
        (0, 1, 0, 0, 0),
        (1, 0, 1, 4, 0),
        (1, 1, 1, 4, 0),
        (48, 1, 0, 4, 1),
    ] {
        let t = Totals::read([0, slot << 24], 4, standing, hour).unwrap();
        assert_eq!((t.kcal, t.hours), (kcal, expected));
    }
}

include!("p67_storage_fixture.rs");
#[path = "../core/src/platform/p67_health/p65.rs"]
mod p65;
#[path = "../core/src/platform/p67_health/storage.rs"]
mod storage;
fn same_day(day: Day) -> bool {
    day.date == DAY.date && fs(|s| s.clock.pop_front() != Some(0))
}
const VIGOR_FILE: &[u8] = b"/data/fitness/view/vigor/20261212_vigor_v1\n\0";
#[test]
fn first_save_and_interleaved_vigor_edits() {
    let mut edit = p65::activity(DAY, None).unwrap();
    assert_eq!(p65::current(DAY), Ok(0));
    fs(|s| assert!(s.files.is_empty()));
    edit.changed = CALORIES | INTENSITY | STAND;
    edit.calories = 345;
    edit.intensity = 30;
    edit.standing = 5;
    let later = Day {
        now: DAY.now + 90,
        ..DAY
    };
    let mut saved = p65::activity(later, Some(edit)).unwrap();
    assert_eq!(p65::activity(later, None), Ok(saved));
    assert_eq!(p65::set(later, 0, 1256), Ok(1256));
    saved.changed = STAND;
    assert_eq!(p65::activity(later, Some(saved)), Err(STALE));
    assert_eq!(p65::set(later, 0, 598), Err(STALE));
    fs(|s| {
        assert_eq!(s.reloads, 2);
        assert!(s.handles.is_empty());
        assert_eq!(s.files.len(), 1);
        let b = &s.files[VIGOR_FILE];
        assert_eq!(u32_at(b, 8), later.now);
        assert_eq!(u32_at(b, HEADER + VIGOR_BASE + 4), 345);
        assert_eq!(u32_at(b, HEADER + COUNTS), 30 | (5 << 16));
    });
}
#[test]
fn preserve_chart_pending_and_tail_and_never_overwrite_truncated_data() {
    p65::set(DAY, 0, 120).unwrap();
    let mut raw = fs(|s| s.files[VIGOR_FILE].clone());
    raw[HEADER..HEADER + VIGOR_BASE].fill(0xa5);
    raw[HEADER + COUNTS + 3] = 48;
    raw[HEADER + DELTA] = 70;
    raw[HEADER + DELTA + 2] = 6;
    raw[HEADER + DELTA + 6] = 1;
    raw[HEADER + VIGOR_BASE + 15..HEADER + HOUR_FLAGS].fill(0x5a);
    raw[VIGOR - 16..].fill(0xab);
    put(VIGOR_FILE, &raw);
    assert_eq!(p65::current(DAY), Ok(190));
    assert_eq!(p65::set(DAY, 190, 69), Err(-16));
    assert_eq!(p65::set(DAY, 190, 230), Ok(230));
    codec::put(&mut raw, HEADER + VIGOR_BASE, 160);
    let mut edit = p65::activity(DAY, None).unwrap();
    assert_eq!((edit.calories, edit.standing), (6, 1));
    edit.changed = CALORIES | STAND;
    edit.calories = 26;
    edit.standing = 4;
    p65::activity(DAY, Some(edit)).unwrap();
    codec::put(&mut raw, HEADER + VIGOR_BASE + 4, 20);
    raw[HEADER + COUNTS + 2] = 3;
    fs(|s| assert_eq!(s.files[VIGOR_FILE], raw));
    raw.pop();
    put(VIGOR_FILE, &raw);
    assert_eq!(p65::set(DAY, 230, 50), Err(INVALID));
    fs(|s| assert_eq!(s.files[VIGOR_FILE], raw));
}
#[test]
fn rollback_vigor_after_midnight_and_skip_failed_refresh() {
    fs(|s| s.clock.extend([1, 0]));
    assert_eq!(p65::set(DAY, 0, 414), Err(STALE));
    fs(|s| {
        assert!(s.files.is_empty());
        assert_eq!(s.reloads, 0);
    });
    p65::set(DAY, 0, 414).unwrap();
    fs(|s| s.fail_sync = true);
    assert_eq!(p65::set(DAY, 414, 200), Err(-5));
    fs(|s| s.clock.extend([1, 0]));
    assert_eq!(p65::set(DAY, 414, 200), Err(STALE));
    assert_eq!(p65::current(DAY), Ok(414));
    fs(|s| {
        assert_eq!(s.files.len(), 1);
        assert_eq!(s.reloads, 1);
    });
}
