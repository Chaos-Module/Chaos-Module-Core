//! UI owns the lease between jobs. A single short-lived task runs all radio IPC.
//! No application pointer, UI object or module code crosses the task boundary.
use crate::platform::{native_modules, p67_local_name::Lease};
use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicU8, Ordering},
};

const IDLE: u8 = 0;
const BUSY: u8 = 1;
const DONE: u8 = 2;
const COLD: i32 = -61;
static PHASE: AtomicU8 = AtomicU8::new(IDLE);
struct Job {
    lease: Lease,
    target: Option<[u8; 64]>,
    result: Result<[u8; 64], i32>,
}
struct Exchange(UnsafeCell<Job>);
// Release/Acquire on PHASE hands exclusive access to the worker and back.
// UI functions are only called by the verified UI owner.
unsafe impl Sync for Exchange {}
static JOB: Exchange = Exchange(UnsafeCell::new(Job {
    lease: Lease::new(),
    target: None,
    result: Err(COLD),
}));
static mut OWNER: u32 = 0;
static mut RELEASING: bool = false;

extern "C" fn execute(_: i32, _: *mut *mut u8) -> i32 {
    if PHASE.load(Ordering::Acquire) != BUSY {
        return -1;
    }
    unsafe {
        let job = &mut *JOB.0.get();
        job.result = job.lease.transact(job.target);
    }
    PHASE.store(DONE, Ordering::Release);
    0
}

unsafe fn queue(owner: u32, target: Option<[u8; 64]>) -> i32 {
    if OWNER != 0 && OWNER != owner || PHASE.load(Ordering::Acquire) != IDLE {
        return -16;
    }
    let previous_owner = OWNER;
    OWNER = owner;
    (*JOB.0.get()).target = target;
    PHASE.store(BUSY, Ordering::Release);
    if native_modules::spawn(b"chaos.name\0", execute) <= 0 {
        OWNER = previous_owner;
        (*JOB.0.get()).result = if previous_owner == 0 {
            Err(COLD)
        } else {
            Err(-5)
        };
        PHASE.store(IDLE, Ordering::Release);
        return -5;
    }
    0
}

pub unsafe fn request(owner: u32, bytes: &[u8]) -> i32 {
    if bytes.len() > 31
        || core::str::from_utf8(bytes).map_or(true, |s| s.chars().any(char::is_control))
    {
        return -22;
    }
    let mut name = [0; 64];
    name[..bytes.len()].copy_from_slice(bytes);
    queue(owner, Some(name))
}

pub unsafe fn snapshot(owner: u32, out: *mut u8) -> i32 {
    if OWNER != 0 && OWNER != owner {
        return -16;
    }
    if PHASE.load(Ordering::Acquire) != IDLE {
        return -11;
    }
    match (*JOB.0.get()).result {
        Err(COLD) => {
            let rc = queue(owner, None);
            if rc == 0 {
                -11
            } else {
                rc
            }
        }
        Err(e) => e,
        Ok(name) => {
            let n = name.iter().position(|&c| c == 0).unwrap_or(64);
            core::ptr::copy_nonoverlapping(name.as_ptr(), out, n);
            n as i32
        }
    }
}

pub unsafe fn poll() -> Option<u32> {
    if PHASE
        .compare_exchange(DONE, IDLE, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        Some(OWNER)
    } else {
        None
    }
}

/// None means defer the lifecycle transition until the worker gives back the lease.
pub unsafe fn release(owner: u32) -> Option<bool> {
    if OWNER != owner {
        return Some(true);
    }
    if PHASE.load(Ordering::Acquire) != IDLE {
        return None;
    }
    if (*JOB.0.get()).lease.held() {
        if RELEASING {
            RELEASING = false;
            return Some(false);
        }
        if queue(owner, Some([0; 64])) != 0 {
            return Some(false);
        }
        RELEASING = true;
        return None;
    }
    RELEASING = false;
    OWNER = 0;
    (*JOB.0.get()).result = Err(COLD);
    Some(true)
}
