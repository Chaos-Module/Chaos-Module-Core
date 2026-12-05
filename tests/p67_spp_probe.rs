#![no_std]

#[path = "../core/src/platform/p67_spp.rs"]
mod spp;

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
use spp::{Callbacks, Error, ProxyEvents, ProxyState, Server};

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
mod native_modules;

#[cfg(chaos_spp_mirage)]
#[allow(dead_code)]
mod generated_identity {
    include!(env!("CHAOS_SPP_IDENTITY"));
}

#[cfg(chaos_spp_mirage)]
mod mirage {
    use super::{
        generated_identity as identity, generated_symbols::SYMBOLS, native_modules, spp_probe,
    };
    use core::{ffi::c_void, mem};

    const LOG: &[u8] = b"/data/chaos/spp-probe.state\0";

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
        let stopped = spp_probe(1);
        let mut report_line = *b"start=000\nstop=000\n";
        write_hex(&mut report_line[6..9], started);
        write_hex(&mut report_line[15..18], stopped);
        report(&report_line);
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
