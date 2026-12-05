//! One file mutation at a time, submitted on the UI owner and executed by intake.

use crate::platform::directory::{can_remove_cube_entry, remove_cube_entry};
use chaos_sdk::DATA_RELATIVE_PATH_BYTES;
use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicI32, AtomicU32, AtomicU8, Ordering},
};

const IDLE: u8 = 0;
const QUEUED: u8 = 1;
const RUNNING: u8 = 2;
const FINISHED: u8 = 3;
const NOTIFIED: u8 = 4;
const DETACHED: u8 = 5;

struct Removal {
    path: [u8; DATA_RELATIVE_PATH_BYTES],
    length: usize,
    kind: u8,
}

struct Mailbox {
    state: AtomicU8,
    owner: AtomicU32,
    removal: UnsafeCell<Removal>,
    result: AtomicI32,
}

// Only the UI owner submits and receives. The worker claims QUEUED before
// reading the removal, then publishes the result before the slot can be reused.
unsafe impl Sync for Mailbox {}

static MAILBOX: Mailbox = Mailbox {
    state: AtomicU8::new(IDLE),
    owner: AtomicU32::new(0),
    removal: UnsafeCell::new(Removal {
        path: [0; DATA_RELATIVE_PATH_BYTES],
        length: 0,
        kind: 0,
    }),
    result: AtomicI32::new(0),
};

pub(crate) fn submit(owner: u32, path: &[u8], kind: u8) -> i32 {
    if !can_remove_cube_entry(path, kind) {
        return -13;
    }
    if MAILBOX.state.load(Ordering::Acquire) != IDLE {
        return -16;
    }
    unsafe {
        let removal = &mut *MAILBOX.removal.get();
        removal.path[..path.len()].copy_from_slice(path);
        removal.length = path.len();
        removal.kind = kind;
    }
    MAILBOX.owner.store(owner, Ordering::Relaxed);
    MAILBOX.state.store(QUEUED, Ordering::Release);
    0
}

pub(crate) fn advance() {
    if MAILBOX
        .state
        .compare_exchange(QUEUED, RUNNING, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let removal = unsafe { &*MAILBOX.removal.get() };
    let result = remove_cube_entry(&removal.path[..removal.length], removal.kind);
    MAILBOX.result.store(result, Ordering::Relaxed);
    if MAILBOX
        .state
        .compare_exchange(RUNNING, FINISHED, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        MAILBOX.state.store(IDLE, Ordering::Release);
    }
}

pub(crate) fn notify(owner: u32) -> bool {
    MAILBOX.owner.load(Ordering::Relaxed) == owner
        && MAILBOX
            .state
            .compare_exchange(FINISHED, NOTIFIED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
}

pub(crate) fn result(owner: u32) -> i32 {
    let state = MAILBOX.state.load(Ordering::Acquire);
    if state == IDLE || MAILBOX.owner.load(Ordering::Relaxed) != owner {
        return -61;
    }
    if !matches!(state, FINISHED | NOTIFIED) {
        return 1;
    }
    let result = MAILBOX.result.load(Ordering::Relaxed);
    MAILBOX.state.store(IDLE, Ordering::Release);
    result
}

pub(crate) fn revoke(owner: u32) {
    if MAILBOX.owner.load(Ordering::Relaxed) == owner {
        let _ =
            MAILBOX
                .state
                .try_update(Ordering::AcqRel, Ordering::Acquire, |state| match state {
                    QUEUED | FINISHED | NOTIFIED => Some(IDLE),
                    RUNNING => Some(DETACHED),
                    _ => None,
                });
    }
}
