//! Shared firmware SAR bindings. The BT owner dispatches both CCN1 clients
//! on N67. P65 and P67 have a separate Android SPP service.
#[cfg(chaos_lvgl8)]
pub(crate) use super::native_modules::monotonic_ms;
#[cfg(not(chaos_lvgl8))]
pub(crate) use super::p67_proxy::monotonic_ms;
use crate::generated_symbols::{connect as abi, SYMBOLS};
use core::{
    ffi::c_void,
    ptr,
};

/// Bounded walk: the firmware list is short, and a corrupt link must not spin.
const MAX_NODES: usize = 64;
// All three firmware list walkers follow the previous link from head.prev.
const NODE_PREV: usize = 4;
const NODE_CONN: usize = 12;
/// Connection layout: handle at +6, receive callback at +12 (+ `abi` value).
const CONN_HANDLE: usize = 6;

/// One `struct l2_packet`: 28 bytes on this ABI (see abi/connect.toml).
#[repr(C)]
pub(crate) struct Packet {
    pub channel: u8,
    pub opcode: u8,
    pub reserved: u16,
    pub payload: *mut c_void,
    pub len: u16,
    pub padding: u16,
    pub complete: usize,
    pub complete_cookie: usize,
    pub sent: usize,
    pub sent_cookie: usize,
}

const _: () = assert!(core::mem::size_of::<Packet>() == abi::PACKET_SIZE);

/// True for a word-aligned pointer into this SoC's RAM windows.
fn ram(value: usize) -> bool {
    value & 3 == 0
        && ((0x2000_0000..=0x2400_ffff).contains(&value)
            || (0x3000_0000..=0x3fff_ffff).contains(&value))
}

unsafe fn read(addr: usize) -> usize {
    ptr::read_volatile(addr as *const usize)
}

unsafe fn write(addr: usize, value: usize) {
    ptr::write_volatile(addr as *mut usize, value);
}

/// Walk the live connection list. `node + 4` links the previous node, `node + 12`
/// points at the connection, which carries the handle and receive callback.
unsafe fn each_connection(mut visit: impl FnMut(usize, u16, usize)) {
    let head = abi::CONNECTIONS;
    let mut node = read(head + NODE_PREV);
    for _ in 0..MAX_NODES {
        if !ram(node) || node == head {
            return;
        }
        let link = read(node + NODE_PREV);
        let conn = read(node + NODE_CONN);
        if ram(conn) {
            let handle = ptr::read_volatile((conn + CONN_HANDLE) as *const u16);
            let callback = read(conn + abi::RX_CALLBACK_OFFSET);
            visit(conn, handle, callback);
        }
        if link == node {
            return;
        }
        node = link;
    }
}

/// Arguments of the SAR receive callback on this firmware (five, unbuffered).
#[derive(Clone, Copy)]
pub(crate) struct RxArgs {
    pub channel: u8,
    pub opcode: u8,
    pub payload: *mut c_void,
    pub len: u16,
}

/// Negotiated SAR payload size for a connection, or `None` when it is unknown.
pub(crate) unsafe fn mtu(handle: u16) -> Option<u16> {
    let mut found = None;
    each_connection(|conn, current, _| {
        if current == handle {
            found = Some(ptr::read_volatile((conn + abi::MTU_OFFSET) as *const u16));
        }
    });
    found.filter(|mtu| *mtu > 256)
}

/// The session bound to a connection handle.
pub(crate) unsafe fn session(handle: u16) -> *mut c_void {
    let f: unsafe extern "C" fn(u16) -> *mut c_void = core::mem::transmute(SYMBOLS.l2_session);
    f(handle)
}

/// AES-128-CTR over one frame. `decrypt` runs the cipher without advancing it,
/// which is what a probe needs before routing the frame.
pub(crate) unsafe fn crypto(
    session: *mut c_void,
    decrypt: bool,
    input: *const u8,
    output: *mut u8,
    len: u16,
) -> bool {
    // Prototype order on this AP: (session, encrypt, len, in, out).
    let f: unsafe extern "C" fn(*mut c_void, i32, u16, *const u8, *mut u8) -> i32 =
        core::mem::transmute(SYMBOLS.l2_crypto);
    f(session, i32::from(!decrypt), len, input, output) == 0
}

/// Queue one frame on the BT owner. The caller keeps the payload alive until the
/// `sent` callback runs.
pub(crate) unsafe fn send(
    session: *mut c_void,
    payload: *mut c_void,
    len: u16,
    complete: usize,
    sent: usize,
    cookie: usize,
) -> bool {
    let packet = Packet {
        channel: abi::L2_CHANNEL as u8,
        opcode: abi::L2_OPCODE as u8,
        reserved: 0,
        payload,
        len,
        padding: 0,
        complete,
        complete_cookie: cookie,
        sent,
        sent_cookie: cookie,
    };
    let f: unsafe extern "C" fn(*mut c_void, *const Packet) -> i32 =
        core::mem::transmute(SYMBOLS.l2_send);
    f(session, &packet) == 0
}

/// Only substitute the original receiver. Revisit the live list on refresh
/// and shutdown, so no pointer survives the firmware freeing a connection.
pub(crate) unsafe fn plugin_receiver(ours: usize, enabled: bool) -> bool {
    #[cfg(chaos_lvgl8)]
    let pair = (SYMBOLS.terminal_sched_lock, SYMBOLS.terminal_sched_unlock);
    #[cfg(not(chaos_lvgl8))]
    let pair = (SYMBOLS.nuttx_sched_lock, SYMBOLS.nuttx_sched_unlock);
    let lock: unsafe extern "C" fn() -> i32 = core::mem::transmute(pair.0);
    let unlock: unsafe extern "C" fn() -> i32 = core::mem::transmute(pair.1);
    if lock() != 0 { return false; }
    let stock = SYMBOLS.l2_rx;
    let (from, to) = if enabled { (stock, ours) } else { (ours, stock) };
    each_connection(|conn, _, callback| {
        if callback == from {
            write(conn + abi::RX_CALLBACK_OFFSET, to);
        }
    });
    unlock();
    true
}

pub(crate) unsafe fn default_receive(handle: u16, args: RxArgs) {
    let rx: unsafe extern "C" fn(u16, u8, u8, *mut c_void, u16) = core::mem::transmute(SYMBOLS.l2_rx);
    rx(handle, args.channel, args.opcode, args.payload, args.len);
}
