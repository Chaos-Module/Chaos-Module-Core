// SPDX-License-Identifier: Apache-2.0
//! Retain at most one parsed display book while its manager is enabled.
//! Raw manifests and receipts are dropped. Expired rows cannot be rendered
//! until all six files have matched on an idle launcher surface.
use super::{catalog, journal::DisplayCheck, snapshot::Snapshot, Result, STALE};

pub(super) struct Preview {
    pub(super) rows: Snapshot,
    pub(super) at: u32,
    expired: bool,
    renewal: Option<(u32, DisplayCheck)>,
}

impl Preview {
    pub(super) fn from_display(rows: Snapshot, at: u32) -> Self {
        Self { rows, at, expired: false, renewal: None }
    }

    pub(super) unsafe fn capture(list: Snapshot) -> Option<Self> {
        if list.issues != 0 { return None; }
        Some(Self::from_display(
            list.display_only().ok()?,
            crate::platform::motion_milliseconds()?,
        ))
    }

    pub(super) fn fresh(&self, now: Option<u32>) -> bool {
        !self.expired && catalog::preview_fresh(self.at, now)
    }

    pub(super) fn cancel_renewal(&mut self) {
        self.renewal = None;
    }

    /// True if this tick did IO. Interruptions cancel the partial comparison.
    /// No reads outside Home/More. Never extend the original lease by merely
    /// opening a page or returning from a drag.
    pub(super) fn prepare(&mut self, idle_entry: bool, now: Option<u32>) -> Result<bool> {
        self.expired |= !catalog::preview_fresh(self.at, now);
        let Some(now) = now.filter(|_| idle_entry) else {
            self.renewal = None;
            return Ok(false);
        };
        if !self.expired && now.wrapping_sub(self.at) < 25_000 {
            return Ok(false);
        }
        let (started, check) = self.renewal.get_or_insert_with(|| (now, DisplayCheck::new()));
        if !catalog::preview_fresh(*started, Some(now)) { return Err(STALE); }
        match check.advance(&self.rows.revision)? {
            None => {}
            Some(false) => return Err(STALE),
            Some(true) => {
                self.at = *started;
                self.expired = false;
                self.renewal = None;
            }
        }
        Ok(true)
    }
}
