//! Run Cube lifecycle callbacks on the native UI owner.

use crate::{
    cube_intake::COUNT,
    platform::{self, cube_registration::Resident, native_modules::delay},
};
use core::{
    ffi::c_void,
    mem, ptr,
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering},
};

const UI_POLL_MS: u32 = 150;
const WAIT_US: u32 = 50_000;
const MAX_WAIT: u32 = 20;

#[repr(C)]
struct HostV1 {
    size: u32,
    abi: u32,
    owner: u32,
    open_page: extern "C" fn(u32, u32) -> i32,
    redraw: extern "C" fn(u32),
}

#[cfg(target_pointer_width = "32")]
const _: () = assert!(mem::size_of::<HostV1>() == 20);

impl HostV1 {
    const fn new(owner: u32) -> Self {
        Self {
            size: mem::size_of::<Self>() as u32,
            abi: 1,
            owner,
            open_page,
            redraw,
        }
    }
}

// Navigation is available once a Chaos page owns a foreground module.
extern "C" fn open_page(_owner: u32, _page: u32) -> i32 {
    -38
}

extern "C" fn redraw(_owner: u32) {}

static NEXT_OWNER: AtomicU32 = AtomicU32::new(1);
static REQUEST: AtomicPtr<Request> = AtomicPtr::new(ptr::null_mut());
static DONE: AtomicBool = AtomicBool::new(false);

// Only dispatch_ui accesses these tables. Each host table has a stable address
// from activation until its module successfully releases callbacks.
static mut HOSTS: [HostV1; COUNT] = [const { HostV1::new(0) }; COUNT];
static mut SLOTS: [Slot; COUNT] = [Slot::Disabled; COUNT];

#[derive(Clone, Copy)]
enum Slot {
    Disabled,
    Active(Resident),
    CleanupFailed,
}

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Enable(Resident),
    Disable,
}

#[derive(Clone, Copy)]
pub(crate) enum Outcome {
    Active,
    Disabled,
    ActivationFailed,
    DeactivationFailed,
    RestartRequired,
    UiUnavailable,
}

struct Request {
    index: usize,
    action: Action,
    outcome: Outcome,
}

pub(crate) unsafe fn start() -> *mut c_void {
    platform::lv_timer_create(dispatch_ui, UI_POLL_MS, ptr::null_mut())
}

/// The single Core worker lends the request to the UI owner until completion.
/// An unclaimed request can be cancelled when the UI timer cannot run.
pub(crate) fn run_on_ui(index: usize, action: Action) -> Outcome {
    let mut request = Request {
        index,
        action,
        outcome: Outcome::UiUnavailable,
    };
    let request_ptr = ptr::addr_of_mut!(request);
    DONE.store(false, Ordering::Relaxed);
    REQUEST.store(request_ptr, Ordering::Release);
    let mut waits = 0;
    while !DONE.load(Ordering::Acquire) {
        if waits == MAX_WAIT
            && REQUEST
                .compare_exchange(
                    request_ptr,
                    ptr::null_mut(),
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_ok()
        {
            break;
        }
        delay(WAIT_US);
        waits = waits.saturating_add(1);
    }
    request.outcome
}

unsafe extern "C" fn dispatch_ui(_timer: *mut c_void) {
    let request = REQUEST.swap(ptr::null_mut(), Ordering::AcqRel);
    if request.is_null() {
        return;
    }
    let request = &mut *request;
    request.outcome = transition(request.index, request.action);
    DONE.store(true, Ordering::Release);
}

unsafe fn transition(index: usize, action: Action) -> Outcome {
    if index >= COUNT {
        return Outcome::UiUnavailable;
    }
    let slot = ptr::addr_of_mut!(SLOTS).cast::<Slot>().add(index);
    match (slot.read(), action) {
        (Slot::CleanupFailed, _) => Outcome::RestartRequired,
        (Slot::Active(_), Action::Enable(_)) => Outcome::Active,
        (Slot::Disabled, Action::Disable) => Outcome::Disabled,
        (Slot::Active(resident), Action::Disable) => {
            if (resident.deactivate)() != 0 {
                return Outcome::DeactivationFailed;
            }
            slot.write(Slot::Disabled);
            Outcome::Disabled
        }
        (Slot::Disabled, Action::Enable(resident)) => {
            let Ok(owner) = NEXT_OWNER.try_update(Ordering::Relaxed, Ordering::Relaxed, |owner| {
                owner.checked_add(1)
            }) else {
                return Outcome::RestartRequired;
            };
            let host = ptr::addr_of_mut!(HOSTS).cast::<HostV1>().add(index);
            host.write(HostV1::new(owner));
            if (resident.activate)(host.cast()) == 0 {
                slot.write(Slot::Active(resident));
                return Outcome::Active;
            }
            if (resident.deactivate)() != 0 {
                slot.write(Slot::CleanupFailed);
                return Outcome::RestartRequired;
            }
            Outcome::ActivationFailed
        }
    }
}
