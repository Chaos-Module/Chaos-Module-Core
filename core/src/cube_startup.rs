//! Full startup batches. The worker publishes the exact batch before the UI
//! reports completion. The UI never opens a package file.
use core::sync::atomic::{AtomicU8, Ordering::*};

const SKIP: u8 = 0;
const WAITING: u8 = 1;
const REGISTERING: u8 = 2;
const READY: u8 = 3;
const FAILED: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Progress {
    pub total: u8,
    pub ready: u8,
    pub failed: u8,
    pub next: Option<usize>,
}

const IDLE: u8 = 0;
const SCANNING: u8 = 1;
const LOADING: u8 = 2;

pub(crate) struct Batch<const N: usize> {
    state: AtomicU8,
    slots: [AtomicU8; N],
}

impl<const N: usize> Batch<N> {
    pub const fn new() -> Self {
        Self {
            state: AtomicU8::new(IDLE),
            slots: [const { AtomicU8::new(SKIP) }; N],
        }
    }

    /// Arm before the application page is created. This prevents a fast
    /// re-injection from briefly showing the normal home before the worker has
    /// finished selecting the exact startup batch.
    pub fn arm(&self) {
        self.state.store(SCANNING, Release);
    }

    pub fn begin(&self, include: impl Fn(usize) -> bool) -> bool {
        let mut any = false;
        for (i, phase) in self.slots.iter().enumerate() {
            let selected = include(i);
            any |= selected;
            phase.store(if selected { WAITING } else { SKIP }, Relaxed);
        }
        // Publish the entire selection at once. The UI must never see a
        // false idle frame between finishing the scan and starting the batch.
        self.state.store(if any { LOADING } else { IDLE }, Release);
        any
    }

    pub fn visible(&self) -> bool {
        self.state.load(Acquire) == LOADING
    }
    pub fn expected(&self) -> bool {
        self.state.load(Acquire) != IDLE
    }
    pub fn pending(&self, total: u8) -> Option<Progress> {
        if self.state.load(Acquire) == SCANNING {
            Some(Progress {
                total,
                ready: 0,
                failed: 0,
                next: Some(0),
            })
        } else {
            None
        }
    }
    pub fn dismiss(&self) {
        self.state.store(IDLE, Release);
    }

    // Called after process_package, never during the pre-consent storage scan.
    // Finish a slot once. Later deliveries or manual switches are not startup.
    pub fn observe(&self, i: usize, registering: bool, result: Option<bool>) {
        let phase = &self.slots[i];
        if !matches!(phase.load(Relaxed), WAITING | REGISTERING) {
            return;
        }
        let next = match result {
            Some(true) => READY,
            Some(false) => FAILED,
            None if registering => REGISTERING,
            None => return,
        };
        phase.store(next, Release);
    }

    // A worker may spend the rest of a pass staging other archives before
    // collecting UI receipts. Read live registrations only on the UI owner.
    pub fn progress(&self, active: impl Fn(usize) -> bool) -> Option<Progress> {
        if !self.visible() {
            return None;
        }
        let mut p = Progress {
            total: 0,
            ready: 0,
            failed: 0,
            next: None,
        };
        for (i, phase) in self.slots.iter().enumerate() {
            match phase.load(Acquire) {
                SKIP => continue,
                READY => p.ready += 1,
                REGISTERING if active(i) => p.ready += 1,
                FAILED => p.failed += 1,
                _ => {
                    p.next.get_or_insert(i);
                }
            }
            p.total += 1;
        }
        Some(p)
    }
}

#[cfg(test)]
mod scan_tests {
    use super::*;
    #[test]
    fn early_mount_publication_and_empty_scan() {
        let b = Batch::<3>::new();
        assert!(!b.expected());
        b.arm();
        assert!(b.expected() && !b.visible());
        assert_eq!(b.pending(3).unwrap().ready, 0);
        assert!(b.begin(|i| i == 2));
        assert!(b.expected() && b.visible() && b.pending(3).is_none());
        let p = b.progress(|_| false).unwrap();
        assert_eq!((p.total, p.next), (1, Some(2)));
        b.observe(2, false, Some(true));
        assert_eq!(b.progress(|_| false).unwrap().ready, 1);
        b.dismiss();
        b.arm();
        assert!(!b.begin(|_| false));
        assert!(!b.expected() && b.pending(3).is_none());
        b.arm();
        b.dismiss();
        assert!(!b.expected());
    }
}
