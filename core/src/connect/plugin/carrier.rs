//! One outstanding command. Only the firmware's BT owner receives and sends.
//! A fetch packet cannot enqueue work. Worker and callback transfer exclusive
//! ownership of the two buffers using release/acquire publication.
use super::{access, Service};
use crate::{
    connect::{
        transport,
        wire::{Request, MAX_PACKET, MAX_RECORD},
    },
    generated_symbols::connect as abi,
    platform::{
        l2::{self, monotonic_ms},
        native_modules::{delay, spawn},
    },
};
use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicBool, AtomicU8, Ordering::*},
};
const EMPTY: u8 = 0;
const BUSY: u8 = 1;
const PENDING: u8 = 2;
const READY: u8 = 3;
static STATE: AtomicU8 = AtomicU8::new(EMPTY);
static STARTED: AtomicBool = AtomicBool::new(false);
static SENDING: AtomicBool = AtomicBool::new(false);
static mut INPUT: [u8; MAX_PACKET] = [0; MAX_PACKET];
static mut RESPONSE: [u8; MAX_RECORD] = [0; MAX_RECORD];
static mut META: (u16, u16, usize, u32) = (0, 0, 0, 0);
static mut RX: [u8; MAX_PACKET] = [0; MAX_PACKET];
static mut TX: [u8; MAX_RECORD] = [0; MAX_RECORD];
static mut PAYLOAD: [u8; 512] = [0; 512];
pub(crate) fn start() -> bool {
    if !transport::supported() {
        return false;
    }
    if !STARTED.swap(true, AcqRel)
        && unsafe { spawn(b"chaos.plugin\0", worker) } <= 0
    {
        STARTED.store(false, Release);
        return false;
    }
    true
}
extern "C" fn sent(_: u16, _: i32, _: usize) {
    SENDING.store(false, Release)
}
extern "C" fn receive(handle: u16, channel: u8, opcode: u8, payload: *mut c_void, len: u16) {
    unsafe {
        if transport::enabled()
            && channel as usize == abi::L2_CHANNEL
            && opcode as usize == abi::L2_OPCODE
            && !payload.is_null()
            && len as usize <= MAX_PACKET
        {
            let session = l2::session(handle);
            let buf = ptr::addr_of_mut!(RX).cast::<u8>();
            if !session.is_null() && l2::crypto(session, true, payload.cast(), buf, len) {
                let packet = core::slice::from_raw_parts(buf, len as usize);
                if let Some(q) = Request::decode(packet) {
                    if q.op >= 127 {
                        route(handle, session, packet, q);
                        return;
                    }
                    // N67 also carries the original Android protocol on SAR.
                    #[cfg(chaos_lvgl8)]
                    {
                        transport::push(handle, packet);
                        return;
                    }
                }
            }
        }
        l2::default_receive(
            handle,
            l2::RxArgs {
                channel,
                opcode,
                payload,
                len,
            },
        );
    }
}
unsafe fn route(handle: u16, session: *mut c_void, packet: &[u8], q: Request) {
    let Some(mtu) = l2::mtu(handle) else { return };
    let state = STATE.load(Acquire);
    if q.op != 127 {
        if (state == EMPTY || state == READY)
            && STATE.compare_exchange(state, BUSY, AcqRel, Acquire).is_ok()
        {
            (&mut *ptr::addr_of_mut!(INPUT))[..packet.len()].copy_from_slice(packet);
            META = (handle, mtu, packet.len(), q.id);
            STATE.store(PENDING, Release);
        }
        return;
    }
    if !q.payload.is_empty() || SENDING.swap(true, AcqRel) {
        return;
    }
    let tx = &mut *ptr::addr_of_mut!(TX);
    let mut n = 0;
    if state == READY && STATE.compare_exchange(READY, BUSY, AcqRel, Acquire).is_ok() {
        let (peer, _, count, id) = META;
        if peer == handle && id == q.id {
            n = count;
            tx[..n].copy_from_slice(&(&*ptr::addr_of!(RESPONSE))[..n]);
        }
        STATE.store(READY, Release);
    }
    if n == 0 {
        n = q.encode_reply(14, &[], tx).unwrap_or(0);
    }
    if n <= 4
        || n - 4 + 1 >= mtu as usize
        || !l2::send(
            session,
            tx[4..].as_mut_ptr().cast(),
            (n - 4) as u16,
            0,
            sent as *const () as usize,
            0,
        )
    {
        SENDING.store(false, Release);
    }
}
unsafe fn process(service: &mut Service, now: u64) {
    let (peer, mtu, n, id) = META;
    let input = &(&*ptr::addr_of!(INPUT))[..n];
    let Some(q) = Request::decode(input) else {
        STATE.store(EMPTY, Release);
        return;
    };
    let buf = &mut *ptr::addr_of_mut!(PAYLOAD);
    let result = service.handle(
        peer,
        now,
        mtu,
        Request {
            id,
            op: q.op,
            payload: q.payload,
        },
        buf,
    );
    let (code, len) = result.unwrap_or_else(|e| (e as u8, 0));
    let count = q
        .encode_reply(code, &buf[..len], &mut *ptr::addr_of_mut!(RESPONSE))
        .unwrap_or(0);
    META = (peer, mtu, count, id);
    STATE.store(READY, Release);
}
extern "C" fn worker(_: i32, _: *mut *mut u8) -> i32 {
    let mut service = Service::default();
    let mut next = 0;
    let mut attached = false;
    loop {
        let time = monotonic_ms();
        let now = time.unwrap_or(0);
        let revoked = service.policy.tick(now).unwrap_or(0);
        if revoked != 0 {
            service.transfer.reset();
            super::settings::cancel();
        }
        let enabled = transport::enabled() && time.is_some() && crate::cube_intake::modules_allowed();
        if enabled != attached || enabled && now >= next {
            if unsafe { l2::plugin_receiver(receive as *const () as usize, enabled) } {
                attached = enabled;
            }
            next = now + 1000;
        }
        if !enabled
            || revoked == u16::MAX
            || service.session.current(now).is_none() && access::ONLINE.load(Acquire) != 0
        {
            service.reset();
            let state = STATE.load(Acquire);
            if state != BUSY {
                let _ = STATE.compare_exchange(state, EMPTY, AcqRel, Acquire);
            }
        }
        if enabled
            && STATE
                .compare_exchange(PENDING, BUSY, AcqRel, Acquire)
                .is_ok()
        {
            unsafe { process(&mut service, now) }
        }
        delay(if !enabled {
            200_000
        } else if service.session.current(now).is_some() {
            15_000
        } else {
            50_000
        });
    }
}
