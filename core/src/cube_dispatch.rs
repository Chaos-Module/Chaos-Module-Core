// SPDX-License-Identifier: Apache-2.0
//! Only the worker reads mailboxes. Producers publish an index after the
//! matching request file or UI result is visible. No paths cross this boundary.
use core::sync::atomic::{AtomicBool, Ordering};

const ACTIVE_US: u32 = 10_000;
const CONNECTED_US: u32 = 25_000;
const LISTEN_US: u32 = 100_000;

pub(crate) struct Notices<const N: usize> {
    ready: AtomicBool,
    slots: [AtomicBool; N],
}

impl<const N: usize> Notices<N> {
    pub(crate) const fn new() -> Self {
        Self {
            ready: AtomicBool::new(false),
            slots: [const { AtomicBool::new(false) }; N],
        }
    }

    pub(crate) fn post(&self, index: Option<usize>) {
        if let Some(i) = index {
            let Some(slot) = self.slots.get(i) else {
                return;
            };
            slot.store(true, Ordering::Release);
        }
        self.ready.store(true, Ordering::Release);
    }

    pub(crate) fn take(&self, i: usize) -> bool {
        self.slots[i].swap(false, Ordering::AcqRel)
    }

    pub(crate) fn posted(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }

    /// True requests a targeted round. A full scan remains the fallback for
    /// unannounced file changes, retries and requests crossing a UI action.
    /// Only atomics are polled during the short waits, never the filesystem.
    pub(crate) fn wait(
        &self,
        period_us: u32,
        waiting_ui: bool,
        activity: impl Fn() -> Activity,
        mut sleep: impl FnMut(u32),
    ) -> bool {
        let mut left = period_us;
        while left > 0 {
            if self.posted() && self.ready.swap(false, Ordering::AcqRel) {
                return true;
            }
            let step = if waiting_ui {
                ACTIVE_US
            } else {
                match activity() {
                    Activity::Off => left,
                    Activity::Listening => LISTEN_US,
                    Activity::Connected => CONNECTED_US,
                }
            }
            .min(left);
            sleep(step);
            left -= step;
        }
        false
    }
}

pub(crate) enum Activity {
    Off,
    Listening,
    Connected,
}

#[cfg(test)]
mod tests {
    use super::*;
    const SECOND: u32 = 1_000_000;

    #[test]
    fn ui_completions_wake_only_affected_modules_without_a_full_poll() {
        let q = Notices::<22>::new();
        let mut waited = 0;
        assert!(q.wait(
            SECOND,
            true,
            || Activity::Off,
            |us| {
                waited += us;
                if waited >= 150_000 {
                    q.post(Some(2));
                    q.post(Some(2));
                    q.post(Some(20));
                }
            }
        ));
        assert_eq!(waited, 150_000);
        assert_eq!((0..22).filter(|&i| q.take(i)).collect::<Vec<_>>(), [2, 20]);
        assert!(!q.take(2));
        assert!(!q.posted());
    }

    #[test]
    fn snapshot_and_incoming_notifications_are_independent() {
        let q = Notices::<2>::new();
        let mut waits = vec![];
        assert!(q.wait(
            SECOND,
            false,
            || Activity::Connected,
            |us| {
                waits.push(us);
                q.post(None);
            }
        ));
        assert_eq!(waits, [25_000]);
        assert!(!q.take(0) && !q.take(1));
        q.post(Some(0));
        assert!(q.wait(SECOND, false, || Activity::Listening, |_| unreachable!()));
        assert!(q.take(0));
        q.post(Some(0)); // next request can arrive during the current one
        assert!(q.wait(SECOND, false, || Activity::Off, |_| unreachable!()));
        assert!(q.take(0));
        q.post(Some(2));
        assert!(!q.posted());
    }

    #[test]
    fn no_io_polling_or_short_wakeups_while_idle_and_no_starvation_on_timeout() {
        let q = Notices::<0>::new();
        let mut waits = vec![];
        assert!(!q.wait(SECOND, false, || Activity::Off, |us| waits.push(us)));
        assert_eq!(waits, [SECOND]);
        waits.clear();
        assert!(!q.wait(SECOND, true, || Activity::Off, |us| waits.push(us)));
        assert_eq!(waits.iter().sum::<u32>(), SECOND);
        waits.clear();
        assert!(!q.wait(SECOND, false, || Activity::Listening, |us| waits.push(us)));
        assert_eq!(waits, [100_000; 10]);
    }
}
