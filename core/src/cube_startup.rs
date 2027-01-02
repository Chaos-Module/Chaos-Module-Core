//! Full startup batches. The worker publishes the exact batch before the UI
//! reports completion. The UI never opens a package file.
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering::*};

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

pub(crate) struct Batch<const N: usize> {
    armed: AtomicBool,
    visible: AtomicBool,
    slots: [AtomicU8; N],
}

impl<const N: usize> Batch<N> {
    pub const fn new() -> Self {
        Self {
            armed: AtomicBool::new(false),
            visible: AtomicBool::new(false),
            slots: [const { AtomicU8::new(SKIP) }; N],
        }
    }

    /// Arm before the application page is created. This prevents a fast
    /// re-injection from briefly showing the normal home before the worker has
    /// finished selecting the exact startup batch.
    pub fn arm(&self) {
        self.armed.store(true, Release);
    }

    pub fn begin(&self, include: impl Fn(usize) -> bool) -> bool {
        let mut any = false;
        for (i, phase) in self.slots.iter().enumerate() {
            let selected = include(i);
            any |= selected;
            phase.store(if selected { WAITING } else { SKIP }, Relaxed);
        }
        self.visible.store(any, Release);
        // Never let the UI observe an unarmed, invisible gap while a
        // non-empty startup batch is handed over to the worker.
        self.armed.store(false, Release);
        any
    }

    pub fn visible(&self) -> bool {
        self.visible.load(Acquire)
    }
    pub fn expected(&self) -> bool {
        self.armed.load(Acquire) || self.visible()
    }
    pub fn pending(&self, total: u8) -> Option<Progress> {
        if self.armed.load(Acquire) && !self.visible() {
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
        self.armed.store(false, Release);
        self.visible.store(false, Release);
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
