// SPDX-License-Identifier: Apache-2.0
#![allow(dead_code)]
#[path = "../core/src/platform/p67_health/codec.rs"]
mod codec;
#[path = "../core/src/platform/p67_health/details.rs"]
mod details;
#[path = "../core/src/platform/p67_health/history_v3.rs"]
mod history;
use codec::*;
use details::*;
use history::*;

const DAY: Day = Day {
    date: 20261212,
    midnight: 1797004800,
    now: 1797048000,
    zone: 32,
};

fn write(view: &[u8], edit: Edit) -> Result<Vec<u8>, i32> {
    let mut out = vec![0xa5; MAX_VIEW];
    let size = prepare(DAY, view, edit, &mut out)?;
    out.truncate(size);
    Ok(out)
}
fn create() -> Vec<u8> {
    write(
        &[],
        Edit {
            changed: RANGE | STAGES,
            from: 1380,
            to: 420,
            deep: 25,
            rem: 15,
            ..read(DAY, &[]).unwrap()
        },
    )
    .unwrap()
}

#[test]
fn round_trip_every_stage_boundary() {
    assert_eq!(MAX_VIEW, 62904);
    for minutes in [1, 2, 59, 61, 120, 421, 1439] {
        for deep in 0..=100 {
            let view = write(
                &[],
                Edit {
                    changed: RANGE | STAGES,
                    from: 1440 - minutes,
                    to: 0,
                    deep,
                    rem: (100 - deep) / 2,
                    ..read(DAY, &[]).unwrap()
                },
            )
            .unwrap();
            let n = read(DAY, &view).unwrap();
            let b = &view[HEADER..];
            assert_eq!(n.seconds, minutes * 60);
            assert_eq!(n.to, 0);
            assert_eq!(n.from, 1440 - minutes);
            assert_eq!(b.len(), SUMMARY + usize::from(half(b, 30)) * 12);
            assert_eq!(half(b, 34) + half(b, 36) + half(b, 38), minutes as u16);
            assert_eq!(u32_at(b, b.len() - 4), DAY.midnight);
            assert!(n.deep + n.rem <= 100);
        }
    }
}

#[test]
fn replace_variable_length_middle_record_preserving_other_days_and_measurements() {
    let mut view = create();
    let mut earlier = view[HEADER..].to_vec();
    put(&mut earlier, 0, DAY.date - 1);
    for i in [8, 12, 356, 360, 368, 372, 380, 384] {
        let v = u32_at(&earlier, i);
        put(&mut earlier, i, v - 86400);
    }
    view.splice(HEADER..HEADER, earlier.clone());
    let active = HEADER + earlier.len();
    view[active + 41] = 1;
    view[active + 50] = 0xab;
    view[active + 54] = 0xcd;
    let mut nap = vec![0; SUMMARY];
    put(&mut nap, 0, DAY.date);
    put(&mut nap, 4, 900);
    put(&mut nap, 8, DAY.now - 900);
    put(&mut nap, 12, DAY.now);
    nap[19..21].copy_from_slice(&[32, 128]);
    view.extend_from_slice(&nap);
    put(&mut view, 16, 3);
    let edit = read(DAY, &view).unwrap();
    assert_eq!((edit.seconds, edit.deep, edit.rem), (28800, 25, 15));
    let mut next = write(
        &view,
        Edit {
            changed: STAGES,
            deep: 100,
            rem: 0,
            ..edit
        },
    )
    .unwrap();
    assert_eq!(next.len() + 24, view.len());
    assert_eq!(&next[..active], &view[..active]);
    assert!(next.ends_with(&nap));
    assert_eq!(
        &next[active + 41..active + SUMMARY],
        &view[active + 41..active + SUMMARY]
    );
    let now = read(DAY, &next).unwrap();
    let measured = write(
        &next,
        Edit {
            changed: HRV | PULSE | BREATH | OXYGEN,
            pulse: 53,
            oxygen: 95,
            breathing: 16,
            hrv: 98,
            ..now
        },
    )
    .unwrap();
    next[active + 16..active + 19].copy_from_slice(&[53, 95, 16]);
    next[active + 42..active + 44].copy_from_slice(&98u16.to_le_bytes());
    assert_eq!(measured, next);
    assert_eq!(
        write(
            &next,
            Edit {
                changed: HRV,
                ..now
            }
        ),
        Err(STALE)
    );
    assert_eq!(
        write(
            &view,
            Edit {
                changed: RANGE,
                to: 720,
                ..edit
            }
        ),
        Err(-17)
    );
}

#[test]
fn reject_wrong_lengths_offsets_type_revision_and_inconsistent_timelines() {
    let view = create();
    let edit = read(DAY, &view).unwrap();
    for i in [1, 10, 23, 24, 25, HEADER + SUMMARY - 1, view.len() - 1] {
        assert_eq!(read(DAY, &view[..i]), Err(INVALID));
    }
    for i in [
        0,
        2,
        3,
        14,
        16,
        HEADER + 19,
        HEADER + 30,
        HEADER + 340,
        HEADER + SUMMARY,
        HEADER + SUMMARY + 7,
    ] {
        let mut broken = view.clone();
        broken[i] = if i == HEADER + 19 { 100 } else { 255 };
        assert_eq!(read(DAY, &broken), Err(INVALID), "{i}");
    }
    let mut full = view.clone();
    full.resize(MAX_VIEW + 1, 0);
    assert_eq!(read(DAY, &full), Err(INVALID));
    assert_eq!(
        write(
            &view,
            Edit {
                changed: OXYGEN,
                oxygen: 101,
                ..edit
            }
        ),
        Err(-22)
    );
    assert_eq!(
        write(
            &view,
            Edit {
                changed: RANGE,
                to: 721,
                ..edit
            }
        ),
        Err(-34)
    );
    assert_eq!(
        prepare(
            DAY,
            &view,
            Edit {
                changed: STAGES,
                ..edit
            },
            &mut [0; 32]
        ),
        Err(-28)
    );
}

#[test]
fn legacy_duration_command_preserves_second_precision_and_checks_before() {
    let mut out = vec![0xa5; MAX_VIEW];
    let day = Day {
        now: DAY.midnight + 111,
        ..DAY
    };
    let n = hours(day, &[], 0, 5, 30, &mut out).unwrap();
    let view = &out[..n];
    assert_eq!(u32_at(view, HEADER + 12), day.now);
    assert_eq!(
        hours(day, view, 77, 8, 20, &mut vec![0; MAX_VIEW]),
        Err(STALE)
    );
    assert_eq!(read(day, view).unwrap().seconds, 18000);
}
