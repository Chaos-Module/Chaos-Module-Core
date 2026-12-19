// SPDX-License-Identifier: Apache-2.0
//! Synthetic v1 local views. Build with --cfg chaos_p65.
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
    put(&mut history, 16, 2);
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
