//! Classic Bluetooth server registration for the ChaosConnect service.
//!
//! Client creation, start and shutdown belong to the same dedicated task.
//! Callback functions have static lifetime and must forward events to the
//! owner before touching the session, its files, or the UI.

#[cfg(feature = "cube-intake")]
use super::p67_proxy::Socket;
use crate::generated_symbols::SYMBOLS;
use core::{
    cell::UnsafeCell,
    ffi::c_void,
    mem,
    ptr::NonNull,
    sync::atomic::{AtomicBool, Ordering},
};

#[cfg(chaos_application_service)]
#[path = "p67_discovery.rs"]
mod discovery;

const CHANNEL: u16 = 19;
const UUID: ServiceUuid = ServiceUuid {
    kind: 16,
    padding: [0; 3],
    value: 0x43434e31_0001_4a10_8000_4348414f5301u128.to_le_bytes(),
};

type ConnectionCallback = extern "C" fn(*mut c_void, *const u8, u16, u16, u32);
type PtyCallback = extern "C" fn(*mut c_void, *const u8, u16, u16, *const u8);
#[cfg(not(chaos_p65))]
type ProxyCallback = extern "C" fn(*mut c_void, *const u8, u32, u16, u16, *const u8);

#[repr(C)]
pub(crate) struct Callbacks {
    size: usize,
    pty_open: Option<PtyCallback>,
    connection: ConnectionCallback,
    #[cfg(not(chaos_p65))]
    proxy: ProxyCallback,
}

impl Callbacks {
    #[cfg(chaos_p65)]
    pub(crate) const fn new(connection: ConnectionCallback, open: PtyCallback) -> Self {
        Self {
            size: mem::size_of::<Self>(),
            pty_open: Some(open),
            connection,
        }
    }
    #[cfg(not(chaos_p65))]
    pub(crate) const fn new(connection: ConnectionCallback, proxy: ProxyCallback) -> Self {
        Self {
            size: mem::size_of::<Self>(),
            pty_open: None,
            connection,
            proxy,
        }
    }
}

#[repr(C, align(4))]
struct ServiceUuid {
    kind: u8,
    padding: [u8; 3],
    value: [u8; 16],
}

const _: () = assert!(mem::size_of::<ServiceUuid>() == 20);
#[cfg(target_pointer_width = "32")]
const _: () = assert!(mem::size_of::<Callbacks>() == if cfg!(chaos_p65) { 12 } else { 16 });

const PROXY_NAME_BYTES: usize = 24;
const EVENT_CAPACITY: usize = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Peer {
    pub address: [u8; 6],
    pub port: u16,
}

#[repr(C, align(4))]
struct DeviceAddress([u8; 6]);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProxyState {
    Open([u8; PROXY_NAME_BYTES]),
    Closed,
}

#[derive(Clone, Copy)]
pub(crate) struct ProxyEvent {
    app: usize,
    pub peer: Peer,
    pub state: ProxyState,
}

// Both callbacks and the owner use a try-lock. Any event that cannot be
// delivered in order invalidates the live session rather than losing a close.
pub(crate) struct ProxyEvents {
    locked: AtomicBool,
    lost: AtomicBool,
    pending: UnsafeCell<EventQueue>,
}

struct EventQueue {
    entries: [Option<ProxyEvent>; EVENT_CAPACITY],
    head: usize,
    len: usize,
}

// `pending` is accessed only while holding the atomic lock.
unsafe impl Sync for ProxyEvents {}

impl ProxyEvents {
    pub(crate) const fn new() -> Self {
        Self {
            locked: AtomicBool::new(false),
            lost: AtomicBool::new(false),
            pending: UnsafeCell::new(EventQueue {
                entries: [None; EVENT_CAPACITY],
                head: 0,
                len: 0,
            }),
        }
    }

    /// For the duration of a Vela callback, `address` holds six bytes and
    /// `name`, when present, is a NUL-terminated proxy name.
    pub(crate) unsafe fn capture(
        &self,
        app: *mut c_void,
        address: *const u8,
        state: u32,
        channel: u16,
        port: u16,
        name: *const u8,
    ) {
        if app.is_null() || address.is_null() || channel != CHANNEL {
            return;
        }
        let state = match state {
            0 => {
                let Some(name) = copy_proxy_name(name, port) else {
                    self.lost.store(true, Ordering::Release);
                    return;
                };
                ProxyState::Open(name)
            }
            1 | 3 => ProxyState::Closed,
            _ => return,
        };
        if self.locked.swap(true, Ordering::Acquire) {
            self.lost.store(true, Ordering::Release);
            return;
        }
        let pending = &mut *self.pending.get();
        let event = ProxyEvent {
            app: app as usize,
            peer: Peer {
                address: address.cast::<[u8; 6]>().read(),
                port,
            },
            state,
        };
        if pending.len == EVENT_CAPACITY {
            self.lost.store(true, Ordering::Release);
        } else {
            pending.entries[(pending.head + pending.len) % EVENT_CAPACITY] = Some(event);
            pending.len += 1;
        }
        self.locked.store(false, Ordering::Release);
    }

    /// An error requires discarding the active stream and restarting the listener.
    fn take(&self) -> Result<Option<ProxyEvent>, ()> {
        if self.locked.swap(true, Ordering::Acquire) {
            return Ok(None);
        }
        let pending = unsafe { &mut *self.pending.get() };
        let lost = self.lost.swap(false, Ordering::AcqRel);
        let event = if lost {
            pending.entries.fill(None);
            pending.head = 0;
            pending.len = 0;
            Err(())
        } else if pending.len == 0 {
            Ok(None)
        } else {
            let event = pending.entries[pending.head].take();
            pending.head = (pending.head + 1) % EVENT_CAPACITY;
            pending.len -= 1;
            Ok(event)
        };
        self.locked.store(false, Ordering::Release);
        event
    }

    pub(crate) fn discard_pending(&self) {
        if !self.locked.swap(true, Ordering::Acquire) {
            let pending = unsafe { &mut *self.pending.get() };
            pending.entries.fill(None);
            pending.head = 0;
            pending.len = 0;
            self.lost.store(false, Ordering::Release);
            self.locked.store(false, Ordering::Release);
        }
    }
}

unsafe fn copy_proxy_name(source: *const u8, port: u16) -> Option<[u8; PROXY_NAME_BYTES]> {
    if source.is_null() {
        return None;
    }
    let mut name = [0; PROXY_NAME_BYTES];
    for (offset, byte) in name.iter_mut().enumerate() {
        *byte = source.add(offset).read();
        if *byte == 0 {
            #[cfg(chaos_p65)]
            {
                // The request was already matched to the live SPP channel.
                let _ = port;
                return super::p65_pty::valid_path(&name).then_some(name);
            }
            #[cfg(not(chaos_p65))]
            {
                let digits = name[..offset].strip_prefix(b"btspp-srv-")?;
                if digits.is_empty() || (digits[0] == b'0' && digits.len() > 1) {
                    return None;
                }
                let number = digits.iter().try_fold(0u16, |number, byte| {
                    let digit = byte.checked_sub(b'0').filter(|&digit| digit < 10)?;
                    number.checked_mul(10)?.checked_add(u16::from(digit))
                })?;
                return (number == port).then_some(name);
            }
        }
    }
    None
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Error {
    ClientUnavailable,
    RegisterFailed,
    ListenFailed(i32),
    StopFailed(i32),
    UnregisterFailed(i32),
    RecoveryRequired,
}

pub(crate) struct Server {
    client: Option<NonNull<c_void>>,
    app: Option<NonNull<c_void>>,
    listening: bool,
    uncertain: bool,
    #[cfg(chaos_application_service)]
    window: discovery::Window,
}

impl Server {
    pub(crate) const fn new() -> Self {
        Self {
            client: None,
            app: None,
            listening: false,
            uncertain: false,
            #[cfg(chaos_application_service)]
            window: discovery::Window::Idle,
        }
    }

    pub(crate) fn next_proxy_event(&self, events: &ProxyEvents) -> Result<Option<ProxyEvent>, ()> {
        Ok(events.take()?.filter(|event| {
            self.listening
                && self
                    .app
                    .is_some_and(|app| app.as_ptr() as usize == event.app)
        }))
    }

    /// Run on the owning task after receiving the server's connect event.
    /// The stack must report a bond and current encryption for Classic Bluetooth.
    pub(crate) unsafe fn is_secure_peer(&self, peer: Peer) -> bool {
        let Some(client) = self.client.filter(|_| self.listening) else {
            return false;
        };
        type ReadLink = unsafe extern "C" fn(*mut c_void, *const DeviceAddress, u32) -> bool;
        const BR_EDR: u32 = 1;
        let bonded: ReadLink = mem::transmute(SYMBOLS.bt_device_is_bonded);
        let encrypted: ReadLink = mem::transmute(SYMBOLS.bt_device_is_encrypted);
        let address = DeviceAddress(peer.address);
        bonded(client.as_ptr(), &address, BR_EDR) && encrypted(client.as_ptr(), &address, BR_EDR)
    }

    /// Opening the proxy requires a matching live SPP registration and an
    /// authenticated Classic Bluetooth link. File access still needs local approval.
    #[cfg(feature = "cube-intake")]
    pub(crate) unsafe fn open_peer(&self, event: ProxyEvent) -> Option<Socket> {
        let ProxyState::Open(name) = event.state else {
            return None;
        };
        let app = self.app?;
        if app.as_ptr() as usize != event.app || !self.is_secure_peer(event.peer) {
            return None;
        }
        Socket::open(&name).ok()
    }

    pub(crate) unsafe fn disconnect_peer(&self, peer: Peer) {
        if let (Some(client), Some(app)) = (self.client, self.app) {
            let disconnect: unsafe extern "C" fn(
                *mut c_void,
                *mut c_void,
                *const DeviceAddress,
                u16,
            ) -> i32 = mem::transmute(SYMBOLS.bt_spp_disconnect);
            let address = DeviceAddress(peer.address);
            disconnect(client.as_ptr(), app.as_ptr(), &address, peer.port);
        }
    }

    /// The caller must validate the target and serialize these operations on
    /// the task that owns the firmware client.
    pub(crate) unsafe fn start(&mut self, callbacks: &'static Callbacks) -> Result<(), Error> {
        if self.uncertain {
            return Err(Error::RecoveryRequired);
        }
        if self.listening {
            return Ok(());
        }
        let client = if let Some(client) = self.client {
            client
        } else {
            let create: unsafe extern "C" fn() -> *mut c_void =
                mem::transmute(SYMBOLS.bt_client_create);
            let client = NonNull::new(create()).ok_or(Error::ClientUnavailable)?;
            self.client = Some(client);
            client
        };
        let app = if let Some(app) = self.app {
            app
        } else {
            let register: unsafe extern "C" fn(*mut c_void, *const Callbacks) -> *mut c_void =
                mem::transmute(SYMBOLS.bt_spp_register);
            let Some(app) = NonNull::new(register(client.as_ptr(), callbacks)) else {
                self.release_client(client);
                return Err(Error::RegisterFailed);
            };
            self.app = Some(app);
            app
        };
        let listen: unsafe extern "C" fn(
            *mut c_void,
            *mut c_void,
            u16,
            *const ServiceUuid,
            u8,
        ) -> i32 = mem::transmute(SYMBOLS.bt_spp_listen);
        let status = listen(client.as_ptr(), app.as_ptr(), CHANNEL, &UUID, 1);
        if status != 0 {
            return Err(Error::ListenFailed(status));
        }
        self.listening = true;
        Ok(())
    }

    /// Call on the SPP owner task only. Pass false on connection or cancel.
    #[cfg(chaos_application_service)]
    pub(crate) unsafe fn discovery(
        &mut self,
        requested: bool,
        now_ms: Option<u64>,
    ) -> Result<bool, ()> {
        if !requested && matches!(self.window, discovery::Window::Idle) {
            return Ok(false);
        }
        let client = self.client.filter(|_| self.listening && !self.uncertain).ok_or(())?;
        let get: unsafe extern "C" fn(*mut c_void) -> u8 =
            mem::transmute(SYMBOLS.bt_scan_mode_get);
        let set: unsafe extern "C" fn(*mut c_void, u8, u8) -> u8 =
            mem::transmute(SYMBOLS.bt_scan_mode_set);
        self.window.update(
            requested,
            now_ms,
            || get(client.as_ptr()),
            |mode| set(client.as_ptr(), mode, 1) == 0,
        )
    }

    /// The owner closes any data connection before stopping the service.
    pub(crate) unsafe fn stop(&mut self) -> Result<(), Error> {
        if self.uncertain {
            return Err(Error::RecoveryRequired);
        }
        let Some(client) = self.client else {
            return Ok(());
        };
        // Keep the registered client alive while a restoration needs retrying.
        #[cfg(chaos_application_service)]
        self.discovery(false, None).map_err(|_| Error::StopFailed(-5))?;
        if let Some(app) = self.app {
            if self.listening {
                let stop: unsafe extern "C" fn(*mut c_void, *mut c_void, u16) -> i32 =
                    mem::transmute(SYMBOLS.bt_spp_stop);
                let status = stop(client.as_ptr(), app.as_ptr(), CHANNEL);
                if status != 0 {
                    return Err(Error::StopFailed(status));
                }
                self.listening = false;
            }
            let unregister: unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32 =
                mem::transmute(SYMBOLS.bt_spp_unregister);
            let status = unregister(client.as_ptr(), app.as_ptr());
            // This firmware reports success as 1 for unregister.
            if status != 1 {
                // Firmware can consume the handle before remote confirmation.
                // Leave the client inert until reboot instead of calling it again.
                self.uncertain = true;
                return Err(Error::UnregisterFailed(status));
            }
            self.app = None;
        }
        self.release_client(client);
        Ok(())
    }

    unsafe fn release_client(&mut self, client: NonNull<c_void>) {
        let destroy: unsafe extern "C" fn(*mut c_void) = mem::transmute(SYMBOLS.bt_client_destroy);
        destroy(client.as_ptr());
        self.client = None;
    }
}
