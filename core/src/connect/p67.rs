//! Classic Bluetooth worker. The watch UI opts in and owns every authorization decision.

use super::{
    device::DeviceMailboxes,
    serial::{Carrier, Serial},
};
use crate::platform::{
    native_modules::{delay, spawn},
    p67_proxy::{monotonic_ms, Socket},
    p67_spp::{Callbacks, Peer, ProxyEvents, ProxyState, Server},
};
use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering},
};

const IDLE_POLL_US: u32 = 100_000;
const STREAM_POLL_US: u32 = 5_000;
const RETRY_US: u32 = 500_000;
const MAX_EPOCH: u32 = u32::MAX >> 2;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Status {
    Off,
    Starting,
    Listening,
    Connected,
    Stopping,
    RecoveryRequired,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum Permission {
    Deny = 1,
    Read = 2,
    Transfer = 3,
}

static ENABLED: AtomicBool = AtomicBool::new(false);
static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
static STATUS: AtomicU8 = AtomicU8::new(Status::Off as u8);
static PENDING: AtomicU32 = AtomicU32::new(0);
static DECISION: AtomicU32 = AtomicU32::new(0);
static RESOLVED: AtomicU32 = AtomicU32::new(0);
static EVENTS: ProxyEvents = ProxyEvents::new();
static CALLBACKS: Callbacks = Callbacks::new(connection_callback, proxy_callback);

// The transport has a single owner for the lifetime of the process. Keep the
// Cube snapshot and wire buffers out of the firmware task's 8 KiB stack.
static mut CARRIER: Carrier<'static, DeviceMailboxes> = DeviceMailboxes::carrier();

pub(crate) fn status() -> Status {
    match STATUS.load(Ordering::Acquire) {
        x if x == Status::Starting as u8 => Status::Starting,
        x if x == Status::Listening as u8 => Status::Listening,
        x if x == Status::Connected as u8 => Status::Connected,
        x if x == Status::Stopping as u8 => Status::Stopping,
        x if x == Status::RecoveryRequired as u8 => Status::RecoveryRequired,
        _ => Status::Off,
    }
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

pub(crate) fn supported() -> bool {
    crate::platform::identity::exact_boot_target_matches()
}

extern "C" fn worker(_: i32, _: *mut *mut u8) -> i32 {
    let mut server = Server::new();
    let mut active: Option<(Peer, Socket)> = None;
    let mut epoch = 0;
    let mut listening = false;
    let mut stopping = false;
    let carrier = unsafe { &mut *ptr::addr_of_mut!(CARRIER) };
    loop {
        stopping |= STOP_REQUESTED.swap(false, Ordering::AcqRel);
        if stopping || !ENABLED.load(Ordering::Acquire) {
            end_session(&server, carrier, &mut active);
            RESOLVED.store(0, Ordering::Release);
            listening = false;
            match unsafe { server.stop() } {
                Ok(()) => {
                    stopping = false;
                    EVENTS.discard_pending();
                    STATUS.store(Status::Off as u8, Ordering::Release);
                }
                Err(crate::platform::p67_spp::Error::StopFailed(_)) => {
                    stopping = true;
                    STATUS.store(Status::Stopping as u8, Ordering::Release);
                }
                Err(_) => break,
            }
            delay(RETRY_US);
            continue;
        }
        if !listening {
            STATUS.store(Status::Starting as u8, Ordering::Release);
            match unsafe { server.start(&CALLBACKS) } {
                Ok(()) => listening = true,
                Err(crate::platform::p67_spp::Error::RecoveryRequired) => break,
                Err(_) => {
                    delay(RETRY_US);
                    continue;
                }
            }
        }
        let Some(now) = monotonic_ms() else {
            end_session(&server, carrier, &mut active);
            STATUS.store(Status::Listening as u8, Ordering::Release);
            delay(RETRY_US);
            continue;
        };
        for _ in 0..4 {
            let event = match server.next_proxy_event(&EVENTS) {
                Ok(Some(event)) => event,
                Ok(None) => break,
                Err(()) => {
                    end_session(&server, carrier, &mut active);
                    ENABLED.store(false, Ordering::Release);
                    break;
                }
            };
            match event.state {
                ProxyState::Open(_) if active.is_none() => {
                    if epoch == MAX_EPOCH {
                        ENABLED.store(false, Ordering::Release);
                        break;
                    }
                    if let Some(socket) = unsafe { server.open_peer(event) } {
                        epoch += 1;
                        RESOLVED.store(0, Ordering::Release);
                        carrier.attach(epoch, now);
                        active = Some((event.peer, socket));
                    } else {
                        unsafe { server.disconnect_peer(event.peer) };
                    }
                }
                ProxyState::Closed
                    if active.as_ref().is_some_and(|(peer, _)| *peer == event.peer) =>
                {
                    clear_session(carrier, &mut active);
                }
                _ => (),
            }
        }
        if !ENABLED.load(Ordering::Acquire) || STOP_REQUESTED.load(Ordering::Acquire) {
            continue;
        }
        let decision = DECISION.swap(0, Ordering::AcqRel);
        let permission = match decision & 3 {
            3 => Some(true),
            2 => Some(false),
            _ => None,
        };
        if decision != 0 && carrier.decide(decision >> 2, permission, now) {
            RESOLVED.store(decision, Ordering::Release);
        }
        if let Some((_, socket)) = active.as_mut() {
            if !carrier.poll(socket, now) {
                end_session(&server, carrier, &mut active);
            }
        }
        PENDING.store(
            carrier.pending_approval(now).unwrap_or(0),
            Ordering::Release,
        );
        let (status, interval) = if active.is_some() {
            (Status::Connected, STREAM_POLL_US)
        } else {
            (Status::Listening, if crate::cube_runtime::idle_backoff_requested() { 200_000 } else { IDLE_POLL_US })
        };
        STATUS.store(status as u8, Ordering::Release);
        delay(interval);
    }
    end_session(&server, carrier, &mut active);
    STATUS.store(Status::RecoveryRequired as u8, Ordering::Release);
    ENABLED.store(false, Ordering::Release);
    0
}

fn clear_session(carrier: &mut Carrier<'_, DeviceMailboxes>, active: &mut Option<(Peer, Socket)>) {
    PENDING.store(0, Ordering::Release);
    DECISION.store(0, Ordering::Release);
    // Keep the decision receipt long enough to render it after a rejection closes the stream.
    carrier.disconnect();
    *active = None;
}

fn end_session(
    server: &Server,
    carrier: &mut Carrier<'_, DeviceMailboxes>,
    active: &mut Option<(Peer, Socket)>,
) {
    let peer = active.as_ref().map(|(peer, _)| *peer);
    clear_session(carrier, active);
    if let Some(peer) = peer {
        unsafe { server.disconnect_peer(peer) };
    }
}

impl Serial for Socket {
    fn read(&mut self, output: &mut [u8]) -> Result<usize, ()> {
        Socket::read(self, output).map_err(|_| ())
    }

    fn write(&mut self, bytes: &[u8]) -> Result<usize, ()> {
        Socket::write(self, bytes).map_err(|_| ())
    }
}

#[cfg(chaos_p65)]
extern "C" fn connection_callback(
    app: *mut c_void, address: *const u8, channel: u16, port: u16, state: u32,
) {
    // P65 reports disconnected=0 and connected=2. Only PTY-open supplies a name.
    if state == 0 {
        unsafe { EVENTS.capture(app, address, 1, channel, port, ptr::null()) }
    }
}

#[cfg(chaos_p65)]
extern "C" fn proxy_callback(
    app: *mut c_void, address: *const u8, channel: u16, port: u16, name: *const u8,
) {
    unsafe { EVENTS.capture(app, address, 0, channel, port, name) }
}

#[cfg(not(chaos_p65))]
extern "C" fn connection_callback(_: *mut c_void, _: *const u8, _: u16, _: u16, _: u32) {}

#[cfg(not(chaos_p65))]
extern "C" fn proxy_callback(
    app: *mut c_void,
    address: *const u8,
    state: u32,
    channel: u16,
    port: u16,
    name: *const u8,
) {
    unsafe { EVENTS.capture(app, address, state, channel, port, name) }
}
