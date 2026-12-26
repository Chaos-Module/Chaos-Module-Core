//! Bounded, single-owner asynchronous terminal transport. UI only queues/copies;
//! the Core-owned worker owns PTY descriptors and shell creation/reaping.
use crate::platform;
use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicBool, AtomicU32, AtomicU8, AtomicUsize, Ordering},
};
struct Ring<const N: usize> {
    bytes: UnsafeCell<[u8; N]>,
    head: AtomicUsize,
    tail: AtomicUsize,
}
unsafe impl<const N: usize> Sync for Ring<N> {}
impl<const N: usize> Ring<N> {
    const fn new() -> Self {
        Self {
            bytes: UnsafeCell::new([0; N]),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }
    fn push(&self, bytes: &[u8]) -> bool {
        let h = self.head.load(Ordering::Relaxed);
        let t = self.tail.load(Ordering::Acquire);
        if bytes.len() > N - h.wrapping_sub(t) {
            return false;
        }
        for (i, &b) in bytes.iter().enumerate() {
            unsafe {
                (*self.bytes.get())[h.wrapping_add(i) % N] = b;
            }
        }
        self.head
            .store(h.wrapping_add(bytes.len()), Ordering::Release);
        true
    }
    fn pop(&self, out: &mut [u8]) -> usize {
        let t = self.tail.load(Ordering::Relaxed);
        let h = self.head.load(Ordering::Acquire);
        let n = h.wrapping_sub(t).min(out.len());
        for (i, b) in out[..n].iter_mut().enumerate() {
            *b = unsafe { (*self.bytes.get())[t.wrapping_add(i) % N] };
        }
        self.tail.store(t.wrapping_add(n), Ordering::Release);
        n
    }
    fn clear_idle(&self) {
        self.head.store(0, Ordering::Relaxed);
        self.tail.store(0, Ordering::Relaxed);
    }
}
static TX: Ring<1024> = Ring::new();
static RX: Ring<8192> = Ring::new();
static OWNER: AtomicU32 = AtomicU32::new(0);
static WORKER: AtomicBool = AtomicBool::new(false);
static COMMAND: AtomicU8 = AtomicU8::new(0);
// 0 closed, 1 starting, 2 live. Nonzero means descriptors may still be owned.
static STATE: AtomicU8 = AtomicU8::new(0);
static DROPPED: AtomicBool = AtomicBool::new(false);
fn output(bytes: &[u8]) {
    if !RX.push(bytes) {
        DROPPED.store(true, Ordering::Release);
    }
}
pub fn start(owner: u32) -> i32 {
    if owner == 0 {
        return -22;
    }
    let current = OWNER.load(Ordering::Acquire);
    if current != 0 && current != owner {
        return -16;
    }
    if STATE
        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return -16;
    }
    if current == 0 {
        OWNER.store(owner, Ordering::Release);
        TX.clear_idle();
        RX.clear_idle();
        DROPPED.store(false, Ordering::Release);
    }
    if !WORKER.swap(true, Ordering::AcqRel) {
        #[cfg(chaos_lvgl8)]
        let pid = unsafe { platform::terminal::spawn_worker(worker) };
        #[cfg(not(chaos_lvgl8))]
        let pid = unsafe { platform::native_modules::spawn(b"chaos.terminal\0", worker) };
        if pid <= 0 {
            if current == 0 {
                OWNER.store(0, Ordering::Release);
            }
            WORKER.store(false, Ordering::Release);
            STATE.store(0, Ordering::Release);
            return -5;
        }
    }
    COMMAND.store(1, Ordering::Release);
    0
}
pub fn write(owner: u32, bytes: &[u8]) -> i32 {
    if OWNER.load(Ordering::Acquire) != owner || STATE.load(Ordering::Acquire) != 2 {
        return -19;
    }
    if bytes.len() > 512 || bytes.is_empty() || bytes.contains(&0) {
        return -22;
    }
    if TX.push(bytes) {
        0
    } else {
        -11
    }
}
pub fn read(owner: u32, out: &mut [u8]) -> i32 {
    if OWNER.load(Ordering::Acquire) != owner {
        return -19;
    }
    if DROPPED.swap(false, Ordering::AcqRel) {
        let note = b"\n[output buffer full; some bytes dropped]\n";
        if out.len() < note.len() {
            DROPPED.store(true, Ordering::Release);
            return -28;
        }
        out[..note.len()].copy_from_slice(note);
        return note.len() as i32;
    }
    RX.pop(out) as i32
}
pub fn close(owner: u32) -> i32 {
    if OWNER.load(Ordering::Acquire) != owner {
        return 0;
    }
    if STATE.load(Ordering::Acquire) != 0 {
        COMMAND.fetch_or(2, Ordering::AcqRel);
        return -16;
    }
    OWNER.store(0, Ordering::Release);
    0
}
extern "C" fn worker(_: i32, _: *mut *mut u8) -> i32 {
    let mut session = None;
    let mut pending = [0; 512];
    let mut length = 0;
    let mut written = 0;
    let mut closing = false;
    let mut read_failed = false;
    loop {
        let command = COMMAND.swap(0, Ordering::AcqRel);
        if command & 1 != 0 {
            while TX.pop(&mut pending) > 0 {}
            match platform::terminal::Session::open() {
                Ok(opened) => {
                    session = Some(opened);
                    closing = false;
                    read_failed = false;
                    length = 0;
                    written = 0;
                    STATE.store(2, Ordering::Release);
                    output(b"[NSH started]\n");
                }
                Err(code) => {
                    let mut message = [0u8; 48];
                    let mut cursor = message.len();
                    for byte in b"]\n".iter().rev() {
                        cursor -= 1;
                        message[cursor] = *byte;
                    }
                    let mut number = code.unsigned_abs();
                    loop {
                        cursor -= 1;
                        message[cursor] = b'0' + (number % 10) as u8;
                        number /= 10;
                        if number == 0 { break; }
                    }
                    let prefix = b"[NSH start failed, errno=";
                    message[cursor-prefix.len()..cursor].copy_from_slice(prefix);
                    output(&message[cursor-prefix.len()..]);
                    STATE.store(0, Ordering::Release);
                }
            }
        }
        if command & 2 != 0 {
            closing = true;
        }
        if let Some(active) = session.as_ref() {
            if written == length {
                length = TX.pop(&mut pending);
                written = 0;
                if length == 0 && closing {
                    pending[..5].copy_from_slice(b"exit\n");
                    length = 5;
                    closing = false;
                }
            }
            if written < length {
                let remaining = &pending[written..length];
                let intercept = platform::terminal::intercept_interrupt();
                let control = remaining.iter().position(|&b| b == 3);
                let n = if intercept && control == Some(0) {
                    let result = active.interrupt();
                    if result < 0 {
                        output(b"[NSH interrupt failed]\n");
                    }
                    1
                } else {
                    let end = if intercept {
                        control.unwrap_or(remaining.len())
                    } else {
                        remaining.len()
                    };
                    active.write(&remaining[..end])
                };
                if n > 0 && n as usize <= length - written {
                    written += n as usize;
                } else if n != -4 && n != -11 {
                    output(b"[NSH write failed; session retained]\n");
                    length = 0;
                    written = 0;
                }
            }
            let mut out = [0; 512];
            let n = active.read(&mut out);
            if n > 0 && n as usize <= out.len() {
                output(&out[..n as usize]);
                read_failed = false;
            } else if n == 0 {
                let result = session.take().unwrap().reap();
                output(if result == 0 {
                    b"\n[NSH exited]\n"
                } else {
                    b"\n[NSH wait failed]\n"
                });
                length = 0;
                written = 0;
                STATE.store(0, Ordering::Release);
            } else if n != -4 && n != -11 && !read_failed {
                output(b"[NSH read failed; session retained]\n");
                read_failed = true;
            }
        }
        platform::native_modules::delay(20_000);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ring_is_bounded_and_preserves_partial_reads() {
        let ring = Ring::<8>::new();
        assert!(ring.push(b"abcdef"));
        assert!(!ring.push(b"xyz"));
        let mut first = [0; 3];
        assert_eq!(ring.pop(&mut first), 3);
        assert_eq!(&first, b"abc");
        assert!(ring.push(b"xyz"));
        let mut rest = [0; 8];
        assert_eq!(ring.pop(&mut rest), 6);
        assert_eq!(&rest[..6], b"defxyz");
    }
    #[test]
    fn ring_counters_wrap_without_corrupting_bytes() {
        let ring = Ring::<8>::new();
        ring.head.store(usize::MAX - 3, Ordering::Relaxed);
        ring.tail.store(usize::MAX - 3, Ordering::Relaxed);
        assert!(ring.push(b"abcdefgh"));
        assert!(!ring.push(b"x"));
        let mut out = [0; 8];
        assert_eq!(ring.pop(&mut out), 8);
        assert_eq!(&out, b"abcdefgh");
    }
    #[test]
    fn queued_start_and_close_are_both_retained_until_worker_consumes() {
        assert_eq!(start(17), 0);
        assert_eq!(write(17, b"early"), -19);
        assert_eq!(close(17), -16);
        assert_eq!(COMMAND.swap(0, Ordering::AcqRel), 3);
        assert_eq!(start(18), -16);
        STATE.store(2, Ordering::Release);
        assert_eq!(write(17, b"ok"), 0);
        let mut out = [0; 8];
        assert_eq!(TX.pop(&mut out), 2);
        assert_eq!(&out[..2], b"ok");
        STATE.store(0, Ordering::Release);
        assert_eq!(close(17), 0);
        assert_eq!(OWNER.load(Ordering::Acquire), 0);
    }
}
