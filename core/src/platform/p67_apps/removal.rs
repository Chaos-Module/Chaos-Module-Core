// SPDX-License-Identifier: Apache-2.0
//! The native uninstall call is asynchronous and returns void. Never equate
//! dispatch with success or release preferences on the strength of a timeout.
#[cfg(not(chaos_n67))]
use super::access::snapshot;
#[cfg(chaos_n67)]
fn snapshot() -> super::Result<super::Snapshot> { super::Snapshot::load() }
use super::{bit, catalog::Package, registry, Catalog, LIMIT};

const WAITING: u32 = 8;
const RESULT: u32 = 16;
const CLEANUP_FAILED: u32 = 32;
const INTERVAL: u8 = 6; // six 150 ms UI ticks
const POLLS: u8 = 5;

pub(super) struct Removal {
    keys: [Package; LIMIT],
    requested: u64,
    accepted: u64,
    removed: u64,
    delay: u8,
    remaining: u8,
    status: u32,
}
impl Removal {
    pub const EMPTY: Self = Self {
        keys: [[0; 44]; LIMIT],
        requested: 0,
        accepted: 0,
        removed: 0,
        delay: 0,
        remaining: 0,
        status: 0,
    };

    pub fn busy(&self) -> bool {
        self.remaining != 0
    }
    pub fn begin(&mut self, requested: u64) {
        self.requested = requested;
        self.accepted = 0;
        self.removed = 0;
        self.delay = INTERVAL;
        self.remaining = POLLS;
        self.status = WAITING;
    }
    pub fn accept(&mut self, index: usize, pkg: Package) {
        self.keys[index] = pkg;
        self.accepted |= bit(index);
    }

    pub fn report(&mut self, output: &mut Catalog) {
        output.status |= self.status;
        if self.status & RESULT != 0 {
            for i in 0..LIMIT {
                if self.requested & bit(i) != 0 {
                    output.set(i, self.removed & bit(i) != 0);
                }
            }
            self.status = 0;
        }
    }

    /// One bounded readback per interval. Keep the original bit indices for
    /// reporting even when native teardown changes the order of the catalog.
    pub unsafe fn tick(&mut self) -> bool {
        if !self.busy() {
            return false;
        }
        self.delay -= 1;
        if self.delay != 0 {
            return false;
        }
        self.delay = INTERVAL;
        self.remaining -= 1;
        self.removed = 0;
        let Ok(s) = snapshot() else {
            if !self.busy() {
                self.status = RESULT | CLEANUP_FAILED;
                return true;
            }
            return false;
        };
        for i in 0..LIMIT {
            if self.accepted & bit(i) != 0
                && s.book().find(&self.keys[i]).is_none()
                && registry::absent(&self.keys[i])
            {
                self.removed |= bit(i);
            }
        }
        if self.removed != self.accepted && self.busy() {
            return false;
        }
        self.remaining = 0;
        self.status = RESULT;
        let mut count = 0;
        for i in 0..LIMIT {
            if self.removed & bit(i) != 0 {
                self.keys[count] = self.keys[i];
                count += 1;
            }
        }
        if s.finish_uninstall(&self.keys[..count]).is_err() {
            self.status |= CLEANUP_FAILED;
        }
        true
    }
}
