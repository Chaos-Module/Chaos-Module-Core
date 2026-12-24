//! The UI owns registration. A single worker borrows the resident codec until
//! its last callback returns. Never read the framebuffer on the LVGL timer.
use crate::{
    cube_runtime,
    platform::{self, framebuffer as display, native_modules as tasks},
};
use core::{
    ptr,
    sync::atomic::{AtomicBool, AtomicU32, Ordering::*},
};
type Sink = unsafe extern "C" fn(*const u8, u32, u32) -> i32;
pub(crate) type Encoder = unsafe extern "C" fn(u32, *const u8, u32, Sink) -> i32;
const IDLE: u32 = 0;
const RECORD: u32 = 1;
const ARMED: u32 = 2;
const STILL: u32 = 4;
const FINISH: u32 = 8;
const LIMIT: u32 = 16 * 1024 * 1024;
static STATE: AtomicU32 = AtomicU32::new(IDLE);
// The UI alone inspects LVGL and the dot. The worker only consumes the
// completion signal, never a pointer to a widget or to a Cube callback.
static FRAME_READY: AtomicBool = AtomicBool::new(true);
pub(super) fn frame_ready() {
    FRAME_READY.store(true, Release);
}
// Both the media page and the overlay can observe the same failure.
// A page refresh acknowledges its notification without erasing the result.
const FAILED: u32 = 1;
const ACKNOWLEDGED: u32 = 2;
static RESULT: AtomicU32 = AtomicU32::new(0);
static CHANGED: AtomicU32 = AtomicU32::new(0);
static mut PROVIDER: u32 = 0;
static mut DEFAULTS: u32 = 15;
pub(crate) extern "C" fn defaults(owner: u32, options: u32) -> i32 {
    unsafe {
        if !cube_runtime::service_owner(owner) || owner != PROVIDER {
            return -13;
        }
        if options > 15 {
            return -22;
        }
        DEFAULTS = options;
        0
    }
}
pub(super) fn shortcut(movie: bool) -> i32 {
    let value = unsafe { DEFAULTS };
    if movie {
        run(
            if recording() { 0 } else { 1 },
            value >> 3,
            (value >> 2) & 1,
        )
    } else {
        start_job(5, value & 1, (value >> 1) & 1, true)
    }
}
pub(super) fn busy() -> bool {
    STATE.load(Acquire) != IDLE
}
pub(super) fn success() -> bool {
    RESULT.load(Acquire) == 0
}

static mut CODEC: Option<Encoder> = None;
static mut JOB: (u32, u32) = (0, 0);
static mut BUFFER: [u8; display::FRAME_SIZE] = [0; display::FRAME_SIZE];
static mut OUTPUT: Output = Output {
    fd: -1,
    length: 0,
    used: 0,
    bytes: [0; 16384],
};
struct Output {
    fd: i32,
    length: u32,
    used: usize,
    bytes: [u8; 16384],
}
impl Output {
    unsafe fn flush(&mut self) -> bool {
        if self.used > 0 && !crate::io::fs_write_all(self.fd, &self.bytes[..self.used]) {
            return false;
        }
        self.used = 0;
        true
    }
}
unsafe extern "C" fn sink(data: *const u8, n: u32, offset: u32) -> i32 {
    let out = &mut *ptr::addr_of_mut!(OUTPUT);
    if out.fd < 0 || data.is_null() || n == 0 || n > 4096 {
        return -22;
    }
    let bytes = core::slice::from_raw_parts(data, n as usize);
    if offset != u32::MAX {
        if offset.checked_add(n).is_none_or(|end| end > out.length) {
            return -5;
        }
        // A GIF delay typically points into the pending block. Patching it
        // in place avoids a flush and two seeks on every small delta frame.
        let base = out.length - out.used as u32;
        if offset >= base {
            let start = (offset - base) as usize;
            out.bytes[start..start + bytes.len()].copy_from_slice(bytes);
        } else {
            let disk = bytes.len().min((base - offset) as usize);
            if !display::seek(out.fd, offset)
                || !crate::io::fs_write_all(out.fd, &bytes[..disk])
                || !display::seek(out.fd, base)
            {
                return -5;
            }
            out.bytes[..bytes.len() - disk].copy_from_slice(&bytes[disk..]);
        }
    } else {
        if out.length > LIMIT - n {
            return -27;
        }
        if out.used + bytes.len() > out.bytes.len() && !out.flush() {
            return -5;
        }
        out.bytes[out.used..out.used + bytes.len()].copy_from_slice(bytes);
        out.used += bytes.len();
        out.length += n;
    }
    0
}
pub(crate) extern "C" fn register(o: u32, cb: Option<Encoder>) -> i32 {
    unsafe {
        if !cube_runtime::service_owner(o) {
            return -13;
        }
        if PROVIDER != 0 && PROVIDER != o {
            return -16;
        }
        if STATE.load(Acquire) != IDLE {
            return -16;
        }
        if let Some(f) = cb {
            if !cube_runtime::valid_handler(o, f as usize) {
                return -13;
            }
        }
        DEFAULTS = 15;
        CODEC = cb;
        PROVIDER = if cb.is_some() { o } else { 0 };
        RESULT.store(0, Relaxed);
        CHANGED.store(0, Relaxed);
        0
    }
}
pub extern "C" fn media_state(o: u32) -> i32 {
    if !unsafe { cube_runtime::service_owner(o) } {
        return -13;
    }
    let s = STATE.load(Acquire);
    if s == IDLE
        && RESULT
            .compare_exchange(FAILED, ACKNOWLEDGED, AcqRel, Acquire)
            .is_ok()
    {
        return -5;
    }
    s as i32
}
pub(crate) unsafe fn refresh() {
    let owner = CHANGED.swap(0, AcqRel);
    if owner != 0 && PROVIDER == owner {
        crate::cube_pages::refresh_owner(owner);
    }
}
pub extern "C" fn media(o: u32, op: u32, path: u32, format: u32) -> i32 {
    if !unsafe { cube_runtime::service_owner(o) } {
        return -13;
    }
    run(op, path, format)
}
pub(super) fn recording() -> bool {
    STATE.load(Acquire) == RECORD
}
pub(super) fn run(op: u32, path: u32, format: u32) -> i32 {
    start_job(op, path, format, false)
}
fn start_job(op: u32, path: u32, format: u32, notify_dot: bool) -> i32 {
    if path > 1 || format > 1 {
        return -22;
    }
    let state = STATE.load(Acquire);
    let start = match op {
        0 | 3 => {
            if state == IDLE || state == FINISH {
                return 0;
            }
            if (state, op) != (RECORD, 0) && (state, op) != (ARMED, 3) {
                return -16;
            }
            let _ = STATE.compare_exchange(state, FINISH, AcqRel, Acquire);
            return 0;
        }
        1 => RECORD,
        2 => ARMED,
        5 => STILL,
        _ => return -95,
    };
    if state != IDLE {
        return -16;
    }
    unsafe {
        if PROVIDER == 0 {
            return -19;
        }
        let wait = if start == RECORD {
            false
        } else {
            match super::dot::prepare_still(notify_dot) {
                Ok(wait) => wait,
                Err(e) => return e,
            }
        };
        FRAME_READY.store(!wait, Release);
        JOB = (path, format);
        RESULT.store(0, Relaxed);
        STATE.store(start, Release);
        let rc = tasks::spawn(b"chaos_media\0", worker);
        if rc < 0 {
            STATE.store(IDLE, Release);
            if wait {
                super::dot::cancel_still();
            }
            return rc;
        }
    }
    0
}
fn now() -> u32 {
    unsafe { platform::motion_milliseconds().unwrap_or(0) }
}
extern "C" fn worker(_: i32, _: *mut *mut u8) -> i32 {
    let mode = STATE.load(Acquire);
    let result = unsafe {
        if mode == FINISH {
            true
        } else {
            process(mode)
        }
    };
    RESULT.store(if result { 0 } else { FAILED }, Release);
    CHANGED.store(unsafe { PROVIDER }, Release);
    STATE.store(IDLE, Release);
    0
}
unsafe fn process(mode: u32) -> bool {
    let Some(encode) = CODEC else {
        return false;
    };
    let (path, format) = JOB;
    let movie = mode == RECORD;
    let started = now();
    let mut was_on = mode == ARMED && display::power() == 2;
    if !movie {
        // Bound the wait even if the display stops drawing or the timer
        // source goes away. A timeout must never save a stale frame.
        for _ in 0..150 {
            if STATE.load(Acquire) == FINISH {
                return true;
            }
            if FRAME_READY.load(Acquire) {
                break;
            }
            tasks::delay(10000);
        }
        if !FRAME_READY.load(Acquire) {
            return false;
        }
    }
    if mode == ARMED {
        loop {
            if STATE.load(Acquire) != ARMED {
                return true;
            }
            let p = display::power();
            if p == 2 {
                was_on = true;
            } else if was_on && p < 2 {
                break;
            }
            if now().wrapping_sub(started) >= 60000 {
                return true;
            }
            tasks::delay(50000);
        }
        if STATE
            .compare_exchange(ARMED, STILL, AcqRel, Acquire)
            .is_err()
        {
            return true;
        }
    }
    let kind = format + if movie { 2 } else { 0 };
    let dir = if path == 1 {
        b"/data/chaos/media\0".as_slice()
    } else {
        b"/data/offlinelog\0"
    };
    if !platform::directory::ensure_directory(dir) {
        return false;
    }
    let Some((fd, name, temp)) = create(dir, kind) else {
        return false;
    };
    OUTPUT.fd = fd;
    OUTPUT.used = 0;
    OUTPUT.length = 0;
    let ok = if let Some(fb) = display::Framebuffer::open() {
        let encoded = stream(&fb, encode, kind, movie);
        fb.close() && encoded && (&mut *ptr::addr_of_mut!(OUTPUT)).flush()
    } else {
        false
    };
    OUTPUT.fd = -1;
    let closed = platform::fs_close(fd) == 0;
    if ok && closed && tasks::rename_path(&temp, &name) {
        return true;
    }
    tasks::unlink_if_present(&temp);
    false
}
unsafe fn create(dir: &[u8], kind: u32) -> Option<(i32, [u8; 64], [u8; 64])> {
    let ext = [b".bmp".as_slice(), b".png", b".apng", b".gif"][kind as usize];
    let prefix = dir.len() - 1;
    let mut name = [0u8; 64];
    name[..prefix].copy_from_slice(&dir[..prefix]);
    name[prefix..prefix + 7].copy_from_slice(b"/chaos-");
    let end = prefix + 7 + 13;
    name[end..end + ext.len()].copy_from_slice(ext);
    let stamp = u32::try_from(platform::realtime_seconds()?).ok()?;
    let millis = now() % 1000;
    for id in 0..64 {
        let mut seconds = stamp.checked_add((millis + id) / 1000)?;
        let mut sub = (millis + id) % 1000;
        for c in name[prefix + 7..end - 3].iter_mut().rev() {
            *c = b'0' + (seconds % 10) as u8;
            seconds /= 10;
        }
        for c in name[end - 3..end].iter_mut().rev() {
            *c = b'0' + (sub % 10) as u8;
            sub /= 10;
        }
        let mut temp = name;
        temp[end + ext.len()..end + ext.len() + 5].copy_from_slice(b".part");
        if [&name, &temp].iter().any(|p| {
            let fd = platform::fs_open(
                p.as_ptr(),
                platform::O_RDONLY | crate::generated_symbols::FS_O_NOFOLLOW,
                0,
            );
            if fd >= 0 {
                platform::fs_close(fd);
                true
            } else {
                !tasks::missing_file(fd)
            }
        }) {
            continue;
        }
        let fd = platform::fs_open(
            temp.as_ptr(),
            platform::O_WRONLY | platform::O_CREAT | crate::generated_symbols::FS_O_NOFOLLOW,
            0o600,
        );
        if fd >= 0 {
            return Some((fd, name, temp));
        }
        return None;
    }
    None
}
unsafe fn stream(fb: &display::Framebuffer, encode: Encoder, kind: u32, movie: bool) -> bool {
    if encode(kind, ptr::null(), 0, sink) != 0 {
        return false;
    }
    let start = now();
    let mut last = start;
    let mut deadline = start;
    let mut frames = 0;
    // GIF can emit a 12-bit LZW code per pixel plus sub-block headers.
    let bound = if kind == 3 {
        display::FRAME_SIZE as u32 / 2 + 8192
    } else {
        display::FRAME_SIZE as u32 + 24 * chaos_ui::THEME.screen_h as u32 + 256
    };
    loop {
        let t = now();
        if movie
            && (STATE.load(Acquire) != RECORD
                || t.wrapping_sub(start) >= 300000
                || OUTPUT.length > LIMIT - bound)
        {
            break;
        }
        if movie && display::power() != 2 {
            tasks::delay(120000);
            last = now();
            deadline = last;
            continue;
        }
        if !fb.snapshot(&mut *ptr::addr_of_mut!(BUFFER)) {
            return false;
        }
        let delay = if frames == 0 {
            67
        } else {
            t.wrapping_sub(last).clamp(10, 60000)
        };
        if encode(4, ptr::addr_of!(BUFFER).cast(), delay, sink) != 0 {
            return false;
        }
        frames += 1;
        last = t;
        if !movie {
            break;
        }
        // Account for scheduler jitter without turning an encoder overrun
        // into a burst of catch-up frames. Always yield to the UI task.
        deadline = deadline.wrapping_add(67);
        let current = now();
        let wait = deadline.wrapping_sub(current) as i32;
        if wait < 2 {
            deadline = current.wrapping_add(2);
        }
        tasks::delay(wait.clamp(2, 67) as u32 * 1000);
    }
    frames != 0 && encode(5, ptr::null(), 0, sink) == 0
}
