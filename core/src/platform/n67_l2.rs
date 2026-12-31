//! N67 SAR layer-2 transport facts for ChaosConnect.
//!
//! The watch never gets its own SPP socket on this firmware: the phone session
//! is owned by the binding service, so private app traffic has to ride the
//! system transport the way the Canopus and timetable ports do. Every address
//! and offset below comes from `firmwares/n67-3.1.190/{symbols,abi}`, whose
//! entries were matched byte-for-byte against the exact AP; nothing here is a
//! guess (see ADR-015).
//!
//! This module only speaks the transport. Decoding, approval and file work stay
//! in `connect::`.
use crate::generated_symbols::{connect as abi, SYMBOLS};
use core::{
    ffi::c_void,
    ptr,
};

/// Bounded walk: the firmware list is short, and a corrupt link must not spin.
const MAX_NODES: usize = 64;
/// Hook records are bounded by the number of live BT connections.
pub(crate) const MAX_HOOKS: usize = 16;
/// Node layout: `next` at +0, the connection object at +12.
const NODE_NEXT: usize = 0;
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

const _: () = assert!(core::mem::size_of::<Packet>() == 0x1C);

/// One connection whose receive callback slot we own.
#[derive(Clone, Copy)]
pub(crate) struct Hook {
    conn: usize,
    handle: u16,
    previous: usize,
}

impl Hook {
    const EMPTY: Self = Self {
        conn: 0,
        handle: 0,
        previous: 0,
    };
}

/// The set of installed hooks. Kept by the carrier for the session lifetime.
pub(crate) struct Hooks {
    slots: [Hook; MAX_HOOKS],
    /// Connections a later hook chained onto: unloading them would strand it.
    chained: usize,
}

impl Hooks {
    pub(crate) const fn new() -> Self {
        Self {
            slots: [Hook::EMPTY; MAX_HOOKS],
            chained: 0,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.slots.iter().filter(|slot| slot.conn != 0).count()
    }

    pub(crate) fn handle_at(&self, index: usize) -> Option<u16> {
        let slot = self.slots.get(index)?;
        (slot.conn != 0).then_some(slot.handle)
    }

    pub(crate) fn chained(&self) -> usize {
        self.chained
    }

    /// The firmware callback we displaced for `handle`, for chained forwarding.
    pub(crate) fn previous(&self, handle: u16) -> Option<usize> {
        self.slots
            .iter()
            .find(|slot| slot.conn != 0 && slot.handle == handle)
            .map(|slot| slot.previous)
    }
}

/// True for a word-aligned pointer into this SoC's RAM windows.
fn ram(value: usize) -> bool {
    value & 3 == 0
        && ((0x2000_0000..=0x2400_ffff).contains(&value)
            || (0x3000_0000..=0x3fff_ffff).contains(&value))
}

fn thumb(value: usize) -> bool {
    value & 1 == 1
}

unsafe fn read(addr: usize) -> usize {
    ptr::read_volatile(addr as *const usize)
}

unsafe fn write(addr: usize, value: usize) {
    ptr::write_volatile(addr as *mut usize, value);
}

/// Walk the live connection list. `node + 0` links the next node, `node + 12`
/// points at the connection, which carries the handle and receive callback.
unsafe fn each_connection(mut visit: impl FnMut(usize, u16, usize)) {
    let head = abi::CONNECTIONS;
    let mut node = read(head + 4);
    for _ in 0..MAX_NODES {
        if !ram(node) || node == head {
            return;
        }
        let link = read(node + if cfg!(chaos_application_service) { 4 } else { NODE_NEXT });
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

/// Replace the receive callback of every live connection. `ours` must be a
/// Thumb pointer; the previous value is kept so unrelated traffic can be handed
/// back unchanged. Returns the number of connections taken over.
pub(crate) unsafe fn install(hooks: &mut Hooks, ours: usize) -> usize {
    hooks.slots = [Hook::EMPTY; MAX_HOOKS];
    hooks.chained = 0;
    each_connection(|conn, handle, callback| {
        // Only take over a slot that still points at firmware code, and never
        // hook the same connection twice (the carrier refreshes periodically).
        if !thumb(callback) || callback == ours || !ram(conn) {
            return;
        }
        if hooks.slots.iter().any(|slot| slot.conn == conn) {
            return;
        }
        let Some(free) = hooks.slots.iter_mut().find(|slot| slot.conn == 0) else {
            return;
        };
        *free = Hook {
            conn,
            handle,
            previous: callback,
        };
        write(conn + abi::RX_CALLBACK_OFFSET, ours);
    });
    hooks.len()
}

/// Put the previous callbacks back. Returns false when a later hook chained onto
/// ours: the hooks then stay installed instead of abandoning that chain.
pub(crate) unsafe fn remove(hooks: &mut Hooks, ours: usize) -> bool {
    hooks.chained = 0;
    for index in 0..MAX_HOOKS {
        let slot = hooks.slots[index];
        if slot.conn == 0 {
            continue;
        }
        let current = read(slot.conn + abi::RX_CALLBACK_OFFSET);
        if current == ours {
            write(slot.conn + abi::RX_CALLBACK_OFFSET, slot.previous);
            hooks.slots[index] = Hook::EMPTY;
        } else if current == slot.previous {
            // Already restored by somebody else; the record is stale.
            hooks.slots[index] = Hook::EMPTY;
        } else {
            hooks.chained += 1;
        }
    }
    hooks.chained == 0
}

/// Forward an unrelated frame to the callback we displaced for this handle.
pub(crate) unsafe fn forward(hooks: &Hooks, handle: u16, args: RxArgs) {
    let Some(callback) = hooks.previous(handle) else {
        return;
    };
    let handler: unsafe extern "C" fn(u16, u8, u8, *mut c_void, u16) =
        core::mem::transmute(callback);
    handler(handle, args.channel, args.opcode, args.payload, args.len);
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

/// Largest chunk the SAR submit accepts for a connection (`len + 1 < mtu`).
pub(crate) fn chunk_for(mtu: u16, cap: u16) -> u16 {
    if mtu <= 128 {
        return 0;
    }
    let room = mtu - 128;
    if room > cap {
        cap
    } else {
        room
    }
}

/// On 043, only the stock receiver may be substituted. Resolve live slots
/// afresh while scheduling is locked. Never keep a discarded connection pointer.
#[cfg(chaos_application_service)]
pub(crate) unsafe fn plugin_receiver(ours: usize, enabled: bool) -> bool {
    let lock: unsafe extern "C" fn() -> i32 = core::mem::transmute(SYMBOLS.nuttx_sched_lock);
    let unlock: unsafe extern "C" fn() -> i32 = core::mem::transmute(SYMBOLS.nuttx_sched_unlock);
    if lock() != 0 { return false; }
    let mut live = false;
    let stock = SYMBOLS.l2_rx;
    // SAR walks backwards from head.prev. It links new nodes at the front.
    let head = abi::CONNECTIONS;
    let mut node = read(head + 4);
    for _ in 0..MAX_NODES {
        if node == head || !ram(node) { break; }
        let conn = read(node + NODE_CONN);
        if ram(conn) {
            let field = conn + abi::RX_CALLBACK_OFFSET;
            let old = read(field);
            if old == stock || old == ours {
                let new = if enabled { ours } else { stock };
                if old != new { write(field, new); }
                live |= enabled;
            }
        }
        node = read(node + 4);
    }
    unlock();
    live
}

#[cfg(chaos_application_service)]
pub(crate) unsafe fn default_receive(handle: u16, args: RxArgs) {
    let rx: unsafe extern "C" fn(u16, u8, u8, *mut c_void, u16) = core::mem::transmute(SYMBOLS.l2_rx);
    rx(handle, args.channel, args.opcode, args.payload, args.len);
}
