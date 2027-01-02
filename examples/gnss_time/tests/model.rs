// SPDX-License-Identifier: Apache-2.0
#[path = "../../../core/src/cube_runtime/gnss/model.rs"]
mod model;
use model::*;
const T: u64 = 1_798_819_200_000;
fn msg(boot_ms: u64, utc_ms: u64, n: u32) -> [u8; 72] {
    let mut b = [0; 72];
    b[..8].copy_from_slice(&(boot_ms * 1000).to_le_bytes());
    b[8..16].copy_from_slice(&(utc_ms * 1000).to_le_bytes());
    b[60..64].copy_from_slice(&n.to_le_bytes());
    b
}
fn know() -> Fix {
    let mut f = Fix::default();
    for t in [1000, 2000, 3000] {
        assert_eq!(f.feed(&msg(t, T + t, 6), t + 150, 900), t == 3000)
    }
    f
}
#[test]
fn large_division_matches_reference() {
    for k in [
        0,
        1,
        2,
        65535,
        65536,
        u32::MAX as u64,
        u64::MAX,
        T * 1000,
        4_102_444_799_999_999,
    ] {
        assert_eq!(div1000(k), k / 1000)
    }
    let mut x = 4359067001u64;
    for _ in 0..100_000 {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
        assert_eq!(div1000(x), x / 1000)
    }
}
#[test]
fn three_distinct_epochs_required() {
    let mut f = Fix::default();
    for _ in 0..6 {
        assert!(!f.feed(&msg(1000, T + 1000, 6), 1050, 950))
    }
    assert_eq!(f.streak, 1);
    assert_eq!(f.estimate(1300, Some), None);
    let g = know();
    assert_eq!(g.estimate(6287, Some), Some((T / 1000 + 6) as i64))
}
#[test]
fn no_stale_or_future_sample() {
    for t in [0, 200, 999, 4000] {
        let mut f = Fix::default();
        assert!(!f.feed(&msg(t, T, 7), 3000, 1000));
        assert_eq!(f.reason, STALE)
    }
    let g = know();
    assert!(g.estimate(2999, Some).is_none());
    assert!(g.estimate(3000 + HOLD_MS, Some).is_some());
    assert!(g.estimate(3001 + HOLD_MS, Some).is_none());
    assert_eq!(TIMEOUT_MS, 120000)
}
#[test]
fn invalid_time_and_units() {
    for utc in [0, 1, 1_704_067_199_999, 4_102_444_800_000] {
        let mut f = know();
        assert!(!f.feed(&msg(4000, utc, 6), 4050, 500));
        assert_eq!(f.streak, 0);
        assert!(f.estimate(4050, Some).is_none())
    }
}
#[test]
fn invalid_counts() {
    for count in [0, 1, 2, 3, 129, u32::MAX] {
        let mut f = know();
        assert!(!f.feed(&msg(4000, T + 4000, count), 4000, 1));
        assert!(f.estimate(4500, Some).is_none())
    }
}
#[test]
fn jump_resets_streak() {
    let mut f = know();
    assert!(!f.feed(&msg(4000, T + 20000, 8), 4040, 900));
    assert_eq!(f.reason, JUMP);
    assert!(!f.feed(&msg(5000, T + 21000, 8), 5050, 900));
    assert!(f.feed(&msg(6000, T + 22000, 8), 6040, 900));
    assert!(!f.feed(&msg(11000, T + 27000, 8), 11000, 900))
}
#[test]
fn positions_do_not_control_time() {
    let mut f = Fix::default();
    for t in [1000, 2000, 3000] {
        let mut b = msg(t, T + t, 6);
        b[16..60].fill(0xff);
        b[64..].fill(0xff);
        assert_eq!(f.feed(&b, t, 900), t == 3000)
    }
    assert_eq!(f.estimate(3160, Some), Some((T / 1000 + 3) as i64));
}

fn sample(t: u64, raw: u64, n: u32) -> [u8; 72] {
    let mut b = msg(t, 0, n);
    b[8..16].copy_from_slice(&raw.to_le_bytes());
    b
}
#[test]
fn rmc_at_positive_and_negative_offsets() {
    for zone in [28800i64, 0, -18000, 19800, 50400, -43200] {
        let mut f = Fix::default();
        for i in 1..=3 {
            let t = 550000 + i * 1000;
            let raw = (T as i64 / 1000 + i as i64 - zone) as u64;
            assert_eq!(f.feed(&sample(t, raw, 14), t + 100, 550000), i == 3);
        }
        assert_eq!((f.streak, f.reason, f.unit), (3, GOOD, RMC));
        assert_eq!(
            f.estimate(554234, |s| Some(s + zone)),
            Some((T / 1000 + 4) as i64)
        );
        assert_eq!(f.estimate(554234, |_| None), None);
        assert_eq!(f.estimate(554234, |s| Some(s + 50401)), None);
    }
}
#[test]
fn true_utc_never_adjusted_twice() {
    for (scale, unit) in [(1, MILLIS), (1000, MICROS)] {
        let mut f = Fix::default();
        for t in [1000, 2000, 3000] {
            assert_eq!(
                f.feed(&sample(t, (T + t + 875) * scale, 17), t, 950),
                t == 3000
            )
        }
        assert_eq!(f.unit, unit);
        assert_eq!(f.estimate(3125, |_| panic!()), Some((T / 1000 + 4) as i64));
    }
}
#[test]
fn bad_time_is_reported_without_allowing_writes() {
    let mut f = Fix::default();
    for i in 1..=119 {
        let t = i * 1000;
        assert!(!f.feed(&sample(t, u64::MAX, if i < 11 { 14 } else { 17 }), t, 900));
    }
    assert_eq!(
        (f.streak, f.used, f.unit, f.reason, f.raw),
        (0, 17, 0, RANGE, u64::MAX)
    );
    assert!(f.estimate(119100, Some).is_none())
}
#[test]
fn repeated_seconds_and_changed_units() {
    let mut f = Fix::default();
    for t in [1000, 1200, 1650, 1990] {
        assert!(!f.feed(&sample(t, T / 1000, 14), t + 10, 900));
        assert_eq!((f.boot, f.streak), (1000, 1));
    }
    assert!(!f.feed(&sample(2000, T / 1000 + 1, 17), 2010, 900));
    assert_eq!(f.streak, 2);
    assert!(!f.feed(&sample(3000, T + 2000, 17), 3010, 900));
    assert_eq!((f.streak, f.reason), (1, JUMP));
    assert!(f.estimate(3000, Some).is_none());
}
#[test]
fn calendar_limits_leap_year_and_day_rollover() {
    assert_eq!(civil_utc(2024, 1, 1, 0, 0, 0), Some(1704067200));
    assert_eq!(civil_utc(2024, 2, 29, 23, 59, 59), Some(1709251199));
    assert_eq!(civil_utc(2025, 1, 1, 0, 0, 0), Some(1735689600));
    assert_eq!(civil_utc(2099, 12, 31, 23, 59, 59), Some(4102444799));
    for (y, m, d, h, mi, s) in [
        (2025, 2, 29, 0, 0, 0),
        (2023, 1, 1, 0, 0, 0),
        (2024, 0, 1, 0, 0, 0),
        (2026, 3, 0, 0, 0, 0),
        (2100, 1, 1, 0, 0, 0),
        (2026, 1, 1, 24, 0, 0),
        (2026, 1, 1, 0, 60, 0),
        (2026, 1, 1, 0, 0, 60),
    ] {
        assert_eq!(civil_utc(y, m, d, h, mi, s), None)
    }
    let mut f = Fix::default();
    for i in 1..=3 {
        let t = i * 1000;
        f.feed(&sample(t, 1735689596 + i - 28800, 14), t, 500);
    }
    assert_eq!(f.estimate(4100, |s| Some(s + 28800)), Some(1735689600))
}

#[test]fn warm_tracking_must_be_contiguous(){
 let mut track=Track::default();let mut f=know();
 assert!(!track.observe(&f,true));assert_eq!(track.seconds(3000),0);
 for i in 4..=100{let n=i*1000;let yes=f.feed(&msg(n,T+n,14),n,1000);assert!(!track.observe(&f,yes));}
 assert_eq!(track.seconds(100000),97);
 assert_eq!(track.seconds(104000),0);
 assert!(!f.feed(&msg(105000,T+105000,14),105000,1000));
 assert!(!track.observe(&f,false));assert_eq!(track.seconds(105000),0);
 for i in 106..=227{let n=i*1000;let yes=f.feed(&msg(n,T+n,14),n,1000);assert_eq!(track.observe(&f,yes),i==227);}
 assert_eq!(track.seconds(227000),120);assert_eq!(LONG_MS,600000);
}
#[test]fn duplicates_dont_count_towards_warmup(){
 let mut x=Track::default();let mut f=know();
 assert!(!x.observe(&f,true));
 for _ in 0..500 {let yes=f.feed(&msg(3000,T+3000,7),3200,1000);assert!(!x.observe(&f,yes));}
 assert_eq!(x.seconds(3200),0);
}
