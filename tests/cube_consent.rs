// SPDX-License-Identifier: Apache-2.0
//! Run the worker's suspension pass with a deterministic UI mailbox.
#[path = "../core/src/cube_consent.rs"]
mod consent;

#[derive(Default)]
struct WorkerSlot {
    package: &'static str,
    pending: Pending,
    suspending: bool,
    protects_resources: bool,
    watch_failed: bool,
    auto: bool,
    restart_required: bool,
}
#[derive(Default, Copy, Clone)]
enum Pending {
    #[default]
    Idle,
    Enable,
    Close,
    Remove,
}
enum Action {
    Disable,
}
#[derive(Copy, Clone)]
enum Outcome {
    Disabled,
    DeactivationFailed,
    RestartRequired,
    Active,
}

mod cube_runtime {
    use super::*;
    use std::cell::Cell;
    thread_local! {
        pub static HELD: Cell<bool> = const { Cell::new(false) };
        pub static RESULT: Cell<Option<Outcome>> = const { Cell::new(None) };
        pub static REQUESTS: Cell<u32> = const { Cell::new(0) };
    }
    pub fn held(_: usize) -> bool {
        HELD.get()
    }
    pub fn take_result(_: usize) -> Option<Outcome> {
        RESULT.take()
    }
    pub fn submit(_: usize, _: Action) -> bool {
        REQUESTS.set(REQUESTS.get() + 1);
        true
    }
}

fn process_package(i: usize, _: &str, slot: &mut WorkerSlot, _: bool) {
    assert!(!matches!(slot.pending, Pending::Idle));
    if let Some(outcome) = cube_runtime::take_result(i) {
        slot.protects_resources = matches!(outcome, Outcome::Active);
        slot.pending = Pending::Idle;
    }
}

use cube_runtime::{HELD, REQUESTS, RESULT};

#[test]
fn active_and_closed_modules_stay_distinct_across_repeated_withdrawals() {
    let mut closed = WorkerSlot::default();
    let mut open = WorkerSlot::default();
    for cycle in 1..=2 {
        open.auto = false;
        open.protects_resources = true;
        assert!(consent::suspend(0, &mut closed, true));
        assert!(!consent::suspend(1, &mut open, true));
        assert!(!consent::suspend(1, &mut open, true));
        assert_eq!(REQUESTS.get(), cycle);
        RESULT.set(Some(Outcome::Disabled));
        assert!(consent::suspend(1, &mut open, true));
        assert!(consent::suspend(1, &mut open, true));
        assert!(!closed.auto && open.auto && !open.protects_resources);
    }
}

#[test]
fn temporary_failure_retries_without_acknowledging_a_live_module() {
    let mut slot = WorkerSlot {
        protects_resources: true,
        ..Default::default()
    };
    assert!(!consent::suspend(0, &mut slot, true));
    RESULT.set(Some(Outcome::DeactivationFailed));
    assert!(!consent::suspend(0, &mut slot, true));
    assert!(!slot.auto && slot.protects_resources);
    assert!(!consent::suspend(0, &mut slot, true));
    assert_eq!(REQUESTS.get(), 2);
    RESULT.set(Some(Outcome::Disabled));
    assert!(consent::suspend(0, &mut slot, true));
    assert!(slot.auto);
}

#[test]
fn queued_activation_is_parked_but_already_completed_activation_is_stopped() {
    let mut slot = WorkerSlot {
        pending: Pending::Enable,
        ..Default::default()
    };
    HELD.set(true);
    assert!(consent::suspend(0, &mut slot, true));
    assert!(matches!(slot.pending, Pending::Enable));
    assert_eq!(REQUESTS.get(), 0);
    HELD.set(false);
    RESULT.set(Some(Outcome::Active));
    assert!(!consent::suspend(0, &mut slot, true));
    assert_eq!(REQUESTS.get(), 1);
    RESULT.set(Some(Outcome::Disabled));
    assert!(consent::suspend(0, &mut slot, true));
    assert!(slot.auto);
}

#[test]
fn explicit_stop_and_remove_are_never_reversed() {
    for pending in [Pending::Close, Pending::Remove] {
        let mut slot = WorkerSlot {
            pending,
            protects_resources: true,
            ..Default::default()
        };
        assert!(!consent::suspend(0, &mut slot, true));
        RESULT.set(Some(Outcome::Disabled));
        assert!(consent::suspend(0, &mut slot, true));
        assert!(!slot.auto);
    }
    assert_eq!(REQUESTS.get(), 0);
}

#[test]
fn a_failed_activation_with_pinned_resources_cannot_restart() {
    let mut slot = WorkerSlot {
        protects_resources: true,
        ..Default::default()
    };
    assert!(!consent::suspend(0, &mut slot, true));
    RESULT.set(Some(Outcome::RestartRequired));
    assert!(consent::suspend(0, &mut slot, true));
    assert!(slot.restart_required && slot.protects_resources && !slot.auto);
}
