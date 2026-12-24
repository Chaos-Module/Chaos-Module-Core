// SPDX-License-Identifier: Apache-2.0
//! Worker-side quiescence after the consent record has been removed.
use super::{cube_runtime, process_package, Action, Outcome, Pending, WorkerSlot};

pub(super) fn suspend(index: usize, slot: &mut WorkerSlot, driver_ready: bool) -> bool {
    if slot.suspending {
        let Some(outcome) = cube_runtime::take_result(index) else {
            return false;
        };
        slot.suspending = false;
        match outcome {
            Outcome::Disabled => {
                // Keep the user's switch and deployment untouched. The normal
                // one-shot path verifies the package again on re-acceptance.
                slot.protects_resources = false;
                slot.watch_failed = false;
                slot.auto = true;
                return true;
            }
            Outcome::RestartRequired => slot.restart_required = true,
            // A lease or recording can take another UI tick to release.
            _ => return false,
        }
    }

    // Finish requests which already own the mailbox. A held activation has
    // never run and can stay parked until the user grants consent again.
    if matches!(
        slot.pending,
        Pending::Enable | Pending::Close | Pending::Remove
    ) {
        if cube_runtime::held(index) {
            return true;
        }
        process_package(index, slot.package, slot, driver_ready);
        if matches!(
            slot.pending,
            Pending::Enable | Pending::Close | Pending::Remove
        ) {
            return false;
        }
    }

    // A failed activation may pin resources for a restart without a live
    // module. Never discard those files or attempt to reactivate that slot.
    if !slot.protects_resources || slot.restart_required {
        return true;
    }
    slot.suspending = cube_runtime::submit(index, Action::Disable);
    false
}
