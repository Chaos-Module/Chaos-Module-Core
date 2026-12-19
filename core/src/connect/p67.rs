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
const MAX_EPOCH: u32 = u32::MAX >> 3;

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
    #[cfg(chaos_application_service)]
    Media = 4,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Discovery {
    Off,
    Requested,
    Visible,
    Failed,
}

static DISCOVERY: AtomicU8 = AtomicU8::new(Discovery::Off as u8);

pub(crate) fn discovery() -> Discovery {
    match DISCOVERY.load(Ordering::Acquire) {
        1 => Discovery::Requested,
        2 => Discovery::Visible,
        3 => Discovery::Failed,
        _ => Discovery::Off,
    }
}

#[cfg(chaos_application_service)]
pub(crate) fn toggle_discovery() {
    if !enabled() || status() != Status::Listening {
        return;
    }
    let old = discovery();
    let new = match old {
        Discovery::Requested | Discovery::Visible => Discovery::Off,
        _ => Discovery::Requested,
    };
    let _ = DISCOVERY.compare_exchange(old as u8, new as u8, Ordering::AcqRel, Ordering::Acquire);
}

#[cfg(chaos_application_service)]
fn update_discovery(server: &mut Server, listening: bool, now: Option<u64>) {
    let old = discovery();
    let request =
        listening && now.is_some() && matches!(old, Discovery::Requested | Discovery::Visible);
    let new = match unsafe { server.discovery(request, now) } {
        Ok(true) => Discovery::Visible,
        Ok(false) if old == Discovery::Failed && listening => Discovery::Failed,
        Ok(false) => Discovery::Off,
        Err(()) => Discovery::Failed,
    };
    // Never overwrite a cancellation while Bluetooth IPC is in flight.
    if old != new {
        let _ =
            DISCOVERY.compare_exchange(old as u8, new as u8, Ordering::AcqRel, Ordering::Acquire);
    }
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
        x if x == Status::Authorizing as u8 => Status::Authorizing,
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
        DISCOVERY.store(Discovery::Off as u8, Ordering::Release);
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
                (epoch << 3) | permission as u32,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
}

/// Replace the current connection grant set from the watch UI. The value is
/// kept separate from the legacy one-choice decision so older diagnostics and
/// clients retain their original epoch encoding.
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
    let epoch = RESOLVED.load(Ordering::Acquire) >> 3;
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
    if epoch == 0 || value >> 3 != epoch || !enabled() {
        return None;
    }
    match value & 7 {
        1 => Some(Permission::Deny),
        2 => Some(Permission::Read),
        3 => Some(Permission::Transfer),
        #[cfg(chaos_application_service)]
        4 => Some(Permission::Media),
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
            GRANTS_RESOLVED.store(0, Ordering::Release);
            listening = false;
            match unsafe { server.stop() } {
                Ok(()) => {
                    stopping = false;
                    DISCOVERY.store(Discovery::Off as u8, Ordering::Release);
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
            #[cfg(chaos_application_service)]
            update_discovery(&mut server, false, None);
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
                        GRANTS_RESOLVED.store(0, Ordering::Release);
                        carrier.attach(epoch, now);
                        active = Some((event.peer, socket));
                    } else {
                        unsafe { server.disconnect_peer(event.peer) };
                    }
                }
                ProxyState::Open(_)
                    if active.as_ref().is_some_and(|(peer, _)| *peer != event.peer) =>
                {
                    unsafe { server.disconnect_peer(event.peer) };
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
        #[cfg(chaos_application_service)]
        update_discovery(&mut server, active.is_none(), Some(now));
        let decision = DECISION.swap(0, Ordering::AcqRel);
        let grants = GRANT_DECISION.swap(0, Ordering::AcqRel);
        let grants_epoch = grants >> 8;
        let grants_applied = if grants != 0 {
            carrier.set_grants(grants_epoch, Some(grants as u8), now)
        } else {
            false
        };
        if grants_applied {
            GRANTS_RESOLVED.store(grants, Ordering::Release);
            RESOLVED.store(0, Ordering::Release);
        }
        let requested_epoch = decision >> 3;
        let applied = match decision & 7 {
            1 => carrier.decide(requested_epoch, None, now),
            2 => carrier.decide(requested_epoch, Some(false), now),
            3 => carrier.decide(requested_epoch, Some(true), now),
            #[cfg(chaos_application_service)]
            4 => carrier.decide_media(requested_epoch, now),
            _ => false,
        };
        if applied {
            RESOLVED.store(decision, Ordering::Release);
            GRANTS_RESOLVED.store(0, Ordering::Release);
        }
        if let Some((_, socket)) = active.as_mut() {
            if !carrier.poll(socket, now) {
                end_session(&server, carrier, &mut active);
            }
            #[cfg(chaos_application_service)]
            crate::screen_timeout::transfer::publish(carrier.cube_progress());
        }
        PENDING.store(
            carrier.pending_approval(now).unwrap_or(0),
            Ordering::Release,
        );
        let (status, interval) = if active.is_some() {
            let status = if carrier.authorized() {
                Status::Connected
            } else {
                Status::Authorizing
            };
            (status, STREAM_POLL_US)
        } else {
            (
                Status::Listening,
                if crate::cube_runtime::idle_backoff_requested() {
                    200_000
                } else {
                    IDLE_POLL_US
                },
            )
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
    GRANT_DECISION.store(0, Ordering::Release);
    GRANTS_RESOLVED.store(0, Ordering::Release);
    // Only a rejection can remain visible after the transport is gone.
    if RESOLVED.load(Ordering::Acquire) & 7 != Permission::Deny as u32 {
        RESOLVED.store(0, Ordering::Release);
    }
    #[cfg(chaos_application_service)]
    crate::screen_timeout::transfer::publish(None);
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
