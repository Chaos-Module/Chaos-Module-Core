//! N67 carrier: one authenticated CCN1 session over the system L2 transport.
//!
//! The shared SAR receiver routes only legacy operations to this worker.
//! AstroBox has a separate session, authorization policy and response buffer.
use super::{
    device::DeviceMailboxes,
    wire::MAX_PACKET,
    Session,
};
use crate::{
    cube_intake::connect_module,
    platform::{
        l2,
        native_modules::{delay, monotonic_ms, spawn},
    },
};
use core::{
    ptr,
    sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering},
};

const IDLE_POLL_US: u32 = 100_000;
const STREAM_POLL_US: u32 = 5_000;
const RETRY_US: u32 = 500_000;
const MAX_EPOCH: u32 = u32::MAX >> 8;
/// Two frames of pipelining; the peer is bounded by the CCN1 window anyway.
const QUEUE: usize = 2;
/// The SAR submit rejects `len + 1 >= mtu`; keep envelope headroom.
const MTU_HEADROOM: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Status {
    Off,
    Starting,
    Listening,
    Connected,
    Stopping,
    RecoveryRequired,
    Authorizing,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum Permission {
    Deny = 1,
    Read = 2,
    Transfer = 3,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Discovery {
    Off,
    Requested,
    Visible,
    Failed,
}

pub(crate) fn discovery() -> Discovery {
    Discovery::Off
}

static ENABLED: AtomicBool = AtomicBool::new(false);
static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
static STATUS: AtomicU8 = AtomicU8::new(Status::Off as u8);
static PENDING: AtomicU32 = AtomicU32::new(0);
static DECISION: AtomicU32 = AtomicU32::new(0);
static RESOLVED: AtomicU32 = AtomicU32::new(0);
static GRANT_DECISION: AtomicU32 = AtomicU32::new(0);
static GRANTS_RESOLVED: AtomicU32 = AtomicU32::new(0);
static TX_BUSY: AtomicBool = AtomicBool::new(false);

/// One queued envelope: producer is the Bluetooth callback, consumer the worker.
struct Frame {
    handle: u16,
    len: usize,
    data: [u8; MAX_PACKET],
}

impl Frame {
    const EMPTY: Self = Self {
        handle: 0,
        len: 0,
        data: [0; MAX_PACKET],
    };
}

static mut QUEUE_SLOTS: [Frame; QUEUE] = [Frame::EMPTY; QUEUE];
static QUEUE_HEAD: AtomicU8 = AtomicU8::new(0);
static QUEUE_TAIL: AtomicU8 = AtomicU8::new(0);
/// Reply buffer. The transport owns the bytes until the `sent` callback runs.
static mut TX: [u8; MAX_PACKET] = [0; MAX_PACKET];
// The session carries the mailbox snapshot, so it cannot live on the worker's
// stack; it is constructed in place exactly like the P67 carrier.
static mut SESSION: Session<'static, DeviceMailboxes> =
    Session::new(DeviceMailboxes::new(), &connect_module, 1);

pub(crate) fn status() -> Status {
    match STATUS.load(Ordering::Acquire) {
        x if x == Status::Starting as u8 => Status::Starting,
        x if x == Status::Listening as u8 => Status::Listening,
        x if x == Status::Connected as u8 => Status::Connected,
        x if x == Status::Authorizing as u8 => Status::Authorizing,
        x if x == Status::Stopping as u8 => Status::Stopping,
        x if x == Status::RecoveryRequired as u8 => Status::RecoveryRequired,
        _ => Status::Off,
    }
}

pub(crate) fn supported() -> bool {
    crate::platform::identity::exact_boot_target_matches()
}

pub(crate) fn set_enabled(enabled: bool) -> bool {
    if enabled && !supported() {
        return false;
    }
    if status() == Status::RecoveryRequired {
        return false;
    }
    if !enabled {
        STOP_REQUESTED.store(true, Ordering::Release);
    }
    ENABLED.store(enabled, Ordering::Release);
    if enabled && !STARTED.swap(true, Ordering::AcqRel) {
        if unsafe { spawn(b"chaos.connect\0", worker) } <= 0 {
            ENABLED.store(false, Ordering::Release);
            STARTED.store(false, Ordering::Release);
            return false;
        }
    }
    true
}

pub(crate) fn enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

pub(crate) fn pending() -> Option<u32> {
    let epoch = PENDING.load(Ordering::Acquire);
    (epoch != 0 && ENABLED.load(Ordering::Acquire)).then_some(epoch)
}

pub(crate) fn decide(epoch: u32, permission: Permission) -> bool {
    pending() == Some(epoch)
        && DECISION
            .compare_exchange(
                0,
                (epoch << 2) | permission as u32,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
}

/// Replace the current connection grant set from the watch UI.
pub(crate) fn decide_grants(epoch: u32, selected: u8) -> bool {
    if selected & !super::grants::ENABLED != 0 {
        return false;
    }
    let live = pending() == Some(epoch) || authorized_epoch() == Some(epoch);
    live && GRANT_DECISION
        .compare_exchange(
            0,
            (epoch << 8) | u32::from(selected),
            Ordering::AcqRel,
            Ordering::Acquire,
        )
        .is_ok()
}

pub(crate) fn authorized_epoch() -> Option<u32> {
    let epoch = RESOLVED.load(Ordering::Acquire) >> 2;
    let grants = GRANTS_RESOLVED.load(Ordering::Acquire) >> 8;
    (status() == Status::Connected && enabled())
        .then_some(if grants != 0 { grants } else { epoch })
        .filter(|value| *value != 0)
}

pub(crate) fn granted_mask(epoch: u32) -> Option<u8> {
    let value = GRANTS_RESOLVED.load(Ordering::Acquire);
    (value >> 8 == epoch && epoch != 0 && enabled()).then_some(value as u8)
}

pub(crate) fn resolved(epoch: u32) -> Option<Permission> {
    let value = RESOLVED.load(Ordering::Acquire);
    if epoch == 0 || value >> 2 != epoch || !enabled() {
        return None;
    }
    match value & 3 {
        1 => Some(Permission::Deny),
        2 => Some(Permission::Read),
        3 => Some(Permission::Transfer),
        _ => None,
    }
}

pub(super) unsafe fn push(handle: u16, bytes: &[u8]) {
    let head = QUEUE_HEAD.load(Ordering::Relaxed) as usize;
    let next = (head + 1) % QUEUE;
    if next == QUEUE_TAIL.load(Ordering::Acquire) as usize {
        // Peer is bounded by the CCN1 window; dropping is the honest failure.
        return;
    }
    let slot = ptr::addr_of_mut!(QUEUE_SLOTS) as *mut Frame;
    let frame = &mut *slot.add(head);
    frame.handle = handle;
    frame.len = bytes.len();
    frame.data[..bytes.len()].copy_from_slice(bytes);
    QUEUE_HEAD.store(next as u8, Ordering::Release);
}

unsafe fn pop() -> Option<Frame> {
    let tail = QUEUE_TAIL.load(Ordering::Relaxed) as usize;
    if QUEUE_HEAD.load(Ordering::Acquire) as usize == tail {
        return None;
    }
    let slot = ptr::addr_of!(QUEUE_SLOTS) as *const Frame;
    let frame = ptr::read(slot.add(tail));
    QUEUE_TAIL.store(((tail + 1) % QUEUE) as u8, Ordering::Release);
    Some(frame)
}

extern "C" fn sent(_: u16, _: i32, _: usize) {
    TX_BUSY.store(false, Ordering::Release);
}

/// Queue a reply on the Bluetooth owner. The transport keeps the buffer, so a
/// busy link drops the reply instead of corrupting the previous frame.
unsafe fn transmit(handle: u16, bytes: &[u8]) -> bool {
    if bytes.is_empty() || bytes.len() > MAX_PACKET || TX_BUSY.load(Ordering::Acquire) {
        return false;
    }
    let Some(mtu) = l2::mtu(handle) else {
        return false;
    };
    if bytes.len() + MTU_HEADROOM + 1 >= usize::from(mtu) {
        return false;
    }
    let session = l2::session(handle);
    if session.is_null() {
        return false;
    }
    let tx = ptr::addr_of_mut!(TX) as *mut u8;
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), tx, bytes.len());
    TX_BUSY.store(true, Ordering::Release);
    if l2::send(
        session,
        tx.cast(),
        bytes.len() as u16,
        0,
        sent as *const () as usize,
        0,
    ) {
        true
    } else {
        TX_BUSY.store(false, Ordering::Release);
        false
    }
}

extern "C" fn worker(_: i32, _: *mut *mut u8) -> i32 {
    let mut handle = 0u16;
    let mut epoch = 0u32;
    let session = unsafe { &mut *ptr::addr_of_mut!(SESSION) };
    loop {
        if STOP_REQUESTED.swap(false, Ordering::AcqRel) || !ENABLED.load(Ordering::Acquire) {
            session.disconnect();
            QUEUE_TAIL.store(QUEUE_HEAD.load(Ordering::Acquire), Ordering::Release);
            PENDING.store(0, Ordering::Release);
            DECISION.store(0, Ordering::Release);
            GRANT_DECISION.store(0, Ordering::Release);
            GRANTS_RESOLVED.store(0, Ordering::Release);
            RESOLVED.store(0, Ordering::Release);
            STATUS.store(Status::Off as u8, Ordering::Release);
            handle = 0;
            delay(RETRY_US);
            continue;
        }
        let now = monotonic_ms().unwrap_or(0);
        let mut active = false;
        while let Some(frame) = unsafe { pop() } {
            if frame.handle != handle {
                epoch = epoch.wrapping_add(1);
                if epoch == 0 || epoch > MAX_EPOCH {
                    epoch = 1;
                }
                handle = frame.handle;
                RESOLVED.store(0, Ordering::Release);
                GRANT_DECISION.store(0, Ordering::Release);
                GRANTS_RESOLVED.store(0, Ordering::Release);
                session.attach(epoch);
            }
            active = true;
            let alive = session.receive_frame(now, &frame.data[..frame.len], |reply| {
                unsafe { transmit(frame.handle, reply) };
            });
            if !alive {
                handle = 0;
            }
        }
        let decision = DECISION.swap(0, Ordering::AcqRel);
        let grants = GRANT_DECISION.swap(0, Ordering::AcqRel);
        let grants_epoch = grants >> 8;
        let grants_applied = if grants != 0 {
            session.set_grants(grants_epoch, Some(grants as u8), now)
        } else {
            false
        };
        if grants_applied {
            GRANTS_RESOLVED.store(grants, Ordering::Release);
            RESOLVED.store(0, Ordering::Release);
        }
        if decision != 0 && handle != 0 {
            let permission = match decision & 3 {
                3 => Some(true),
                2 => Some(false),
                _ => None,
            };
            if session.decide(decision >> 2, permission, now) {
                RESOLVED.store(decision, Ordering::Release);
                GRANTS_RESOLVED.store(0, Ordering::Release);
            }
        }
        PENDING.store(
            if handle == 0 {
                0
            } else {
                session.pending_approval(now).unwrap_or(0)
            },
            Ordering::Release,
        );
        let (status, interval) = if active {
            (
                if session.authorized() {
                    Status::Connected
                } else {
                    Status::Authorizing
                },
                STREAM_POLL_US,
            )
        } else {
            (Status::Listening, if crate::cube_runtime::idle_backoff_requested() { 200_000 } else { IDLE_POLL_US })
        };
        STATUS.store(status as u8, Ordering::Release);
        delay(interval);
    }
}
