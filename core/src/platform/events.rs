//! Core uses the original P67 event numbers. A native event is borrowed and
//! must stay unchanged when delegated to a firmware class or callback.
const UNKNOWN: u32 = u32::MAX;

#[inline(always)]
pub(crate) const fn filter(code: u32) -> Option<u32> {
    // .031 keeps the original touch/scroll numbers. Its lifecycle events
    // start one slot earlier. Reject unverified intermediate draw events.
    if cfg!(chaos_p65) {
        return match code {
            0..=27 => Some(code),
            36..=47 => Some(code - 1),
            _ => None,
        };
    }
    if !cfg!(chaos_p67_v4) {
        return Some(code);
    }
    // Only subscribe to events used by Core and verified on this firmware.
    match code {
        0..=9 => Some(code),
        11..=14 | 16..=20 => Some(code + 2),
        21..=34 | 36..=37 => Some(code + 3),
        _ => None,
    }
}

#[inline(always)]
pub(crate) const fn received(code: u32) -> u32 {
    if cfg!(chaos_p65) {
        return match code {
            0..=27 => code,
            35..=46 => code + 1,
            _ => UNKNOWN,
        };
    }
    if !cfg!(chaos_p67_v4) {
        return code;
    }
    // A v4-only event delivered to an ALL listener must not alias an older
    // action. In particular, READY (36) must never tear down a live object.
    match code {
        0..=9 => code,
        13..=16 | 18..=22 => code - 2,
        24..=37 | 39..=40 => code - 3,
        _ => UNKNOWN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_and_callbacks_agree() {
        for code in 0..=64 {
            if let Some(native) = filter(code) {
                assert_eq!(received(native), code);
            }
        }
        for (code, native) in [
            (4, 4),
            (7, 7),
            (8, 8),
            (9, 9),
            (11, 13),
            (12, 14),
            (13, 15),
            (20, 22),
            (25, 28),
            (36, 39),
        ] {
            assert_eq!(
                filter(code),
                Some(if cfg!(chaos_p67_v4) { native } else if cfg!(chaos_p65) && code == 36 { 35 } else { code })
            );
        }
    }

    #[test]
    fn new_events_cannot_trigger_old_actions() {
        if cfg!(chaos_p67_v4) {
            for code in [10, 11, 12, 17, 23, 38, 41, 0x7fff] {
                assert_eq!(received(code), UNKNOWN);
            }
            assert_eq!(received(36), 33);
            assert_eq!(filter(0x7fff), None);
        } else if cfg!(chaos_p65) {
            assert_eq!(received(35), 36);
            assert_eq!(received(36), 37);
            assert_eq!(received(32), UNKNOWN);
            assert_eq!(filter(0x7fff), None);
        } else {
            assert_eq!(received(36), 36);
            assert_eq!(filter(0x7fff), Some(0x7fff));
        }
    }
}
