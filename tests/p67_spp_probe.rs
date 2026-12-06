#![no_std]

#[path = "../core/src/platform/p67_spp.rs"]
pub(crate) mod spp;

#[path = "../core/src/mem.rs"]
mod mem;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[allow(dead_code)]
mod generated_symbols {
    include!(env!("CHAOS_SPP_BINDINGS"));
}

use core::ffi::c_void;
use spp::{Callbacks, Error, Peer, ProxyEvents, ProxyState, Server};

extern "C" fn connection(_: *mut c_void, _: *const u8, _: u16, _: u16, _: u32) {}
extern "C" fn proxy(
    app: *mut c_void,
    address: *const u8,
    state: u32,
    channel: u16,
    port: u16,
    name: *const u8,
) {
    unsafe { EVENTS.capture(app, address, state, channel, port, name) }
}

static CALLBACKS: Callbacks = Callbacks::new(connection, proxy);
static EVENTS: ProxyEvents = ProxyEvents::new();
static mut SERVER: Server = Server::new();

#[no_mangle]
pub extern "C" fn spp_probe(command: u32) -> u32 {
    // The harness serializes all commands on one task.
    let server = unsafe { &mut *core::ptr::addr_of_mut!(SERVER) };
    if command == 3 {
        return u32::from(unsafe {
            server.is_secure_peer(Peer {
                address: [1, 2, 3, 4, 5, 6],
                port: 4,
            })
        });
    }
    if command == 4 {
        unsafe {
            server.disconnect_peer(Peer {
                address: [1, 2, 3, 4, 5, 6],
                port: 4,
            })
        };
        return 0;
    }
    if command == 5 {
        EVENTS.discard_pending();
        return 0;
    }
    if command == 2 {
        return match server.next_proxy_event(&EVENTS) {
            Ok(Some(event)) => match event.state {
                ProxyState::Open(name)
                    if name.starts_with(b"btspp-srv-4\0")
                        && event.peer.address == [1, 2, 3, 4, 5, 6] =>
                {
                    0x400 | u32::from(event.peer.port)
                }
                ProxyState::Closed => 0x500 | u32::from(event.peer.port),
                _ => 0x600,
            },
            Ok(None) => 0,
            Err(()) => 4,
        };
    }
    let result = if command == 0 {
        unsafe { server.start(&CALLBACKS) }
    } else {
        unsafe { server.stop() }
    };
    match result {
        Ok(()) => 0,
        Err(Error::ClientUnavailable) => 1,
        Err(Error::RegisterFailed) => 2,
        Err(Error::ListenFailed(status)) => 0x100 | status as u32,
        Err(Error::StopFailed(status)) => 0x200 | status as u32,
        Err(Error::UnregisterFailed(status)) => 0x300 | status as u32,
        Err(Error::RecoveryRequired) => 3,
    }
}

#[cfg(chaos_spp_mirage)]
#[allow(dead_code)]
#[path = "../core/src/platform/native_modules.rs"]
pub(crate) mod native_modules;

#[cfg(chaos_spp_mirage)]
#[path = "../core/src/platform/p67_proxy.rs"]
pub(crate) mod p67_proxy;

#[cfg(chaos_spp_mirage)]
#[allow(dead_code)]
#[path = "../core/src/connect/mod.rs"]
mod connect;

#[cfg(chaos_spp_mirage)]
#[path = "p67_worker_fixture.rs"]
mod worker_fixture;

#[cfg(chaos_spp_mirage)]
use worker_fixture::{cube_intake, io, platform};

#[cfg(chaos_spp_mirage)]
#[allow(dead_code)]
mod generated_identity {
    include!(env!("CHAOS_SPP_IDENTITY"));
}

#[cfg(chaos_spp_mirage)]
mod mirage {
    use super::p67_proxy::{Address, Error as SocketError, Socket, CLOEXEC, NONBLOCK};
    use super::{
        connect::p67::{self, Status},
        generated_identity as identity,
        generated_symbols::SYMBOLS,
        native_modules, spp_probe,
    };
    use core::{ffi::c_void, mem};

    const LOG: &[u8] = b"/data/chaos/spp-probe.state\0";
    const LOCAL: &[u8] = b"chaos-spp-qa-local\0";
    const MISSING: &[u8] = b"chaos-spp-qa-missing\0";
    // Test-only entry points. These create the peer on the same stock kernel.
    const BIND: usize = 0x0C1FD121;
    const LISTEN: usize = 0x0C1FD469;
    const ACCEPT4: usize = 0x0C1CADC5;

    #[used]
    #[link_section = ".init_array"]
    static INIT: extern "C" fn() = start;

    extern "C" fn start() {
        for (address, expected) in [
            (identity::BOOT_VERSION_ADDRESS, identity::FIRMWARE_VERSION),
            (identity::BOOT_BUILD_ADDRESS, identity::FIRMWARE_BUILD),
        ] {
            if expected.iter().enumerate().any(|(offset, byte)| {
                (unsafe { core::ptr::read_volatile((address + offset) as *const u8) }) != *byte
            }) {
                return;
            }
        }
        unsafe {
            if native_modules::spawn(b"chaos.spp.qa\0", worker) <= 0 {
                report(b"worker-failed\n");
            }
        }
    }

    extern "C" fn worker(_: i32, _: *mut *mut u8) -> i32 {
        let started = spp_probe(0);
        let secure = spp_probe(3);
        let stopped = spp_probe(1);
        let loopback = unsafe { socket_roundtrip() };
        let worker = worker_lifecycle();
        let mut report_line = *b"start=000\nstop=000\nlocal=000\nunknown-peer=000\nworker=000\n";
        write_hex(&mut report_line[6..9], started);
        write_hex(&mut report_line[15..18], stopped);
        write_hex(&mut report_line[25..28], loopback);
        write_hex(&mut report_line[42..45], secure);
        write_hex(&mut report_line[53..56], worker);
        report(&report_line);
        0
    }

    fn worker_lifecycle() -> u32 {
        let Some(before) = super::p67_proxy::monotonic_ms() else {
            return 1;
        };
        native_modules::delay(50_000);
        if super::p67_proxy::monotonic_ms().is_none_or(|after| after <= before) {
            return 2;
        }
        if !p67::set_enabled(true) {
            return 3;
        }
        if !wait_for(Status::Listening) {
            return 4;
        }
        if p67::pending().is_some() {
            return 5;
        }
        if !p67::set_enabled(false) || !wait_for(Status::Off) {
            return 6;
        }
        if !p67::set_enabled(true) || !wait_for(Status::Listening) {
            return 7;
        }
        if !p67::set_enabled(false) || !wait_for(Status::Off) {
            return 8;
        }
        0
    }

    fn wait_for(expected: Status) -> bool {
        for _ in 0..30 {
            if p67::status() == expected {
                return true;
            }
            native_modules::delay(100_000);
        }
        false
    }

    unsafe fn socket_roundtrip() -> u32 {
        let bind: extern "C" fn(i32, *const Address, u32) -> i32 = mem::transmute(BIND);
        let listen: extern "C" fn(i32, i32) -> i32 = mem::transmute(LISTEN);
        let accept: extern "C" fn(i32, *mut c_void, *mut u32, i32) -> i32 = mem::transmute(ACCEPT4);
        if Socket::open(MISSING).is_ok() {
            return 1;
        }
        let Ok(listener) = Socket::new() else {
            return 2;
        };
        let Some(address) = Address::new(LOCAL) else {
            return 3;
        };
        if bind(listener.fd(), &address, Address::len()) != 0 || listen(listener.fd(), 1) != 0 {
            return 4;
        }
        let client = match Socket::open(LOCAL) {
            Ok(client) => client,
            Err(SocketError::Os(error)) => return 0x100 | ((error as u32) & 255),
            Err(_) => return 5,
        };
        let peer = accept(
            listener.fd(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            NONBLOCK | CLOEXEC,
        );
        if peer < 0 {
            return 6;
        }
        let peer = Socket::from_owned_fd(peer);
        let mut bytes = [0; 4];
        if client.read(&mut bytes) != Ok(0) || peer.read(&mut bytes) != Ok(0) {
            return 7;
        }
        if client.write(b"ccn1") != Ok(4) || peer.read(&mut bytes) != Ok(4) || &bytes != b"ccn1" {
            return 8;
        }
        if peer.write(b"cba1") != Ok(4) || client.read(&mut bytes) != Ok(4) || &bytes != b"cba1" {
            return 9;
        }
        // Fill the stream without consuming its peer. It must report backpressure.
        let block = [0; 1024];
        if !(0..128).any(|_| matches!(client.write(&block), Ok(size) if size < block.len())) {
            return 10;
        }
        drop(peer);
        if client.read(&mut bytes) != Err(SocketError::PeerClosed) {
            return 11;
        }
        if !matches!(client.write(b"closed"), Err(SocketError::Os(_))) {
            return 12;
        }
        0
    }

    fn write_hex(output: &mut [u8], value: u32) {
        for (index, byte) in output.iter_mut().enumerate() {
            *byte = b"0123456789abcdef"[((value >> ((2 - index) * 4)) & 15) as usize];
        }
    }

    fn report(line: &[u8]) {
        unsafe {
            use super::generated_symbols::{FS_O_CREAT, FS_O_TRUNC, FS_O_WRONLY};
            let open: extern "C" fn(*const u8, i32, i32) -> i32 =
                mem::transmute(SYMBOLS.nuttx_open);
            let write: extern "C" fn(i32, *const c_void, u32) -> i32 =
                mem::transmute(SYMBOLS.nuttx_write);
            let close: extern "C" fn(i32) -> i32 = mem::transmute(SYMBOLS.nuttx_close);
            let fd = open(LOG.as_ptr(), FS_O_CREAT | FS_O_WRONLY | FS_O_TRUNC, 0o600);
            if fd >= 0 {
                write(fd, line.as_ptr().cast(), line.len() as u32);
                close(fd);
            }
        }
    }
}
