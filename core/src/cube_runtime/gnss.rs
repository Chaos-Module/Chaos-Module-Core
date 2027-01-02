// SPDX-License-Identifier: Apache-2.0
//! Only 043; a short lived Core task owns the nonblocking GNSS subscription.
//! No sensor fd, coordinate, Cube callback or user buffer crosses tasks.
mod model;
use crate::{
    cube_pages,
    generated_symbols::SYMBOLS,
    platform::{self, calendar, native_modules as task, p67_proxy::monotonic_ms as now},
};
use core::{
    cell::UnsafeCell,
    mem,
    sync::atomic::{
        AtomicBool, AtomicU32,
        Ordering::{Acquire, Relaxed, Release},
    },
};
use model::*;
const SEARCH: u32 = 1;
const READY: u32 = 2;
const NO_NODE: u32 = 3;
const TIMEOUT: u32 = 4;
const IO: u32 = 5;
const FORMAT: u32 = 6;
const EXPIRED: u32 = 7;
const WRITTEN: u32 = 8;
const WRITE_ERR: u32 = 9;
const VERIFY_ERR: u32 = 10;
const BUSY: u32 = 11;
const CLOCK: u32 = 12;
const WARMED: u32 = 13;
static EXTENDED: AtomicBool = AtomicBool::new(false);
static WARM: AtomicBool = AtomicBool::new(false);
static TRACKED: AtomicU32 = AtomicU32::new(0);
fn limit() -> u64 {
    if EXTENDED.load(Acquire) {
        LONG_MS
    } else {
        TIMEOUT_MS
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct View {
    pub(crate) state: u32,
    pub(crate) used: u32,
    pub(crate) streak: u32,
    pub(crate) reason: u32,
    pub(crate) detail: i32,
    pub(crate) delta: i32,
    pub(crate) year: u32,
    pub(crate) month: u32,
    pub(crate) day: u32,
    pub(crate) hour: u32,
    pub(crate) minute: u32,
    pub(crate) second: u32,
    pub(crate) unit: u32,
    pub(crate) raw_lo: u32,
    pub(crate) raw_hi: u32,
}
#[derive(Clone, Copy, Default)]
struct ResultData {
    fix: Fix,
    state: u32,
    detail: i32,
}
struct End(UnsafeCell<ResultData>);
// The worker writes only once before DONE.store(Release); UI copies only
// after matching Acquire. A new worker cannot start until that copy.
unsafe impl Sync for End {}
static END: End = End(UnsafeCell::new(ResultData {
    fix: Fix {
        unit: 0,
        raw: 0,
        boot: 0,
        utc: 0,
        used: 0,
        streak: 0,
        reason: 0,
    },
    state: 0,
    detail: 0,
}));
static STOP: AtomicBool = AtomicBool::new(false);
static DONE: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
static PROGRESS: AtomicU32 = AtomicU32::new(0);
// Everything below this point except the task and sample functions is UI-only.
static mut OWNER: u32 = 0;
static mut CURRENT: ResultData = ResultData {
    fix: Fix {
        unit: 0,
        raw: 0,
        boot: 0,
        utc: 0,
        used: 0,
        streak: 0,
        reason: 0,
    },
    state: 0,
    detail: 0,
};
static mut LAST: u32 = 0;
static mut NEXT: u64 = 0;
fn error(code: i32) -> i32 {
    if code != -1 {
        return code;
    }
    let get: unsafe extern "C" fn() -> *const i32 =
        unsafe { mem::transmute(SYMBOLS.nuttx_errno_location) };
    unsafe { -get().read().saturating_abs() }
}
fn end(state: u32, detail: i32, fix: Fix) -> ResultData {
    ResultData { state, detail, fix }
}
fn sample(fd: i32, started: u64) -> ResultData {
    let mut fix = Fix::default();
    let mut frames = 0;
    let warm = WARM.load(Acquire);
    let mut tracking = Track::default();
    // Absolute and iteration limits, including continuously queued bad records.
    for _ in 0..5100 {
        if STOP.load(Acquire) {
            return ResultData::default();
        }
        let Some(t) = now() else {
            return end(CLOCK, 0, fix);
        };
        if t < started || t - started >= limit() {
            return end(TIMEOUT, frames, fix);
        }
        let mut bytes = [0u64; LEN / 8];
        let n = unsafe { platform::fs_read(fd, bytes.as_mut_ptr().cast(), LEN as u32) };
        if n == LEN as i32 {
            frames += 1;
            let Some(stamp) = now() else {
                return end(CLOCK, 0, fix);
            };
            if stamp < started || stamp - started >= limit() {
                return end(TIMEOUT, frames, fix);
            }
            let data = unsafe { &*bytes.as_ptr().cast::<[u8; LEN]>() };
            let ready = fix.feed(data, stamp, started);
            if !warm && ready {
                return end(READY, 0, fix);
            }
            if warm && tracking.observe(&fix, ready) {
                return end(WARMED, tracking.seconds(stamp) as i32, fix);
            }
        } else if n < 0 {
            let why = error(n);
            if !matches!(why, -11 | -4 | -61) {
                return end(IO, why, fix);
            }
        } else if n > 0 {
            return end(FORMAT, n, fix);
        }
        if warm {
            TRACKED.store(tracking.seconds(t), Release);
        }
        PROGRESS.store(
            fix.used
                | (fix.streak << 8)
                | ((fix.reason & 0xf) << 12)
                | ((fix.unit & 0xf) << 16)
                | ((((t - started) as u32) / 1000) << 20),
            Release,
        );
        task::delay(125_000);
    }
    end(TIMEOUT, frames, fix)
}
// Only a manual warm-up requests this comparison. Read at most 32 bytes
// from each fixed assistance file on the worker; no payload is exported.
type Fingerprints = [[u8; 32]; 4];
fn headers(dest: &mut Fingerprints) -> u8 {
    let mut mask = 0;
    for (i, path) in [
        b"/data/gps/airoha/EPO_GR_3_X.DAT\0".as_slice(),
        b"/data/gps/airoha/EPO_GAL_3.DAT\0".as_slice(),
        b"/data/gps/airoha/EPO_BDS_3.DAT\0".as_slice(),
        b"/data/gps/c2t/epo.pgl\0".as_slice(),
    ]
    .iter()
    .enumerate()
    {
        if STOP.load(Acquire) {
            break;
        }
        unsafe {
            let fd = platform::fs_open(path.as_ptr(), platform::O_RDONLY | 0x40, 0);
            if fd < 0 {
                continue;
            }
            let n = platform::fs_read(fd, dest[i].as_mut_ptr().cast(), 32);
            if platform::fs_close(fd) == 0 && n == 32 {
                mask |= 1 << i
            }
        }
    }
    mask
}
fn compare(was: u8, snapshot: &Fingerprints) -> i32 {
    let mut latest = [[0; 32]; 4];
    let new = headers(&mut latest);
    let changed = (0..4).any(|i| was & new & (1 << i) != 0 && snapshot[i] != latest[i]);
    // Readability changes and header changes are different signals.
    i32::from(new)
        | if changed {
            16
        } else if was != new {
            32
        } else {
            0
        }
}
fn acquire() -> ResultData {
    let mut snapshot = [[0; 32]; 4];
    let mask = if WARM.load(Acquire) {
        headers(&mut snapshot)
    } else {
        0
    };
    let Some(start) = now() else {
        return end(CLOCK, 0, Fix::default());
    };
    let mut err = -2;
    for path in [
        b"/dev/uorb/sensor_gnss0\0".as_slice(),
        b"/dev/uorb/sensor_gnss\0".as_slice(),
    ] {
        if STOP.load(Acquire) {
            return ResultData::default();
        }
        // 043 uses O_RDONLY=1, O_NONBLOCK=0x40, as in the P67 gyro service.
        let fd = unsafe { platform::fs_open(path.as_ptr(), platform::O_RDONLY | 0x40, 0) };
        if fd < 0 {
            err = error(fd);
            if err != -2 {
                break;
            }
            continue;
        }
        let mut result = sample(fd, start);
        let closed = unsafe { platform::fs_close(fd) };
        if closed != 0 {
            return end(IO, error(closed), result.fix);
        }
        if result.state == WARMED && !STOP.load(Acquire) {
            result.detail = compare(mask, &snapshot);
        }
        return result;
    }
    end(NO_NODE, err, Fix::default())
}
extern "C" fn worker(_: i32, _: *mut *mut u8) -> i32 {
    let result = acquire();
    unsafe { *END.0.get() = result }
    DONE.store(true, Release);
    0
}
unsafe fn collect() {
    if RUNNING.load(Relaxed) && DONE.swap(false, Acquire) {
        if OWNER != 0 && !STOP.load(Acquire) {
            CURRENT = *END.0.get()
        }
        RUNNING.store(false, Release);
    }
}
pub(super) unsafe fn release(owner: u32) {
    if OWNER == owner {
        STOP.store(true, Release);
        OWNER = 0;
        CURRENT = ResultData::default();
        LAST = 0;
        NEXT = 0;
    }
}
pub(super) unsafe fn tick() {
    let active = OWNER;
    if active != 0 && (!cube_pages::visible_owner(active) || !crate::cube_intake::modules_allowed())
    {
        release(active);
    }
    let was = RUNNING.load(Relaxed);
    collect();
    if OWNER == 0 {
        return;
    }
    if was && !RUNNING.load(Relaxed) {
        cube_pages::refresh_owner(OWNER);
        return;
    }
    if CURRENT.state == SEARCH {
        let progress = PROGRESS.load(Acquire);
        if progress != LAST {
            LAST = progress;
            if !cube_pages::satellite::update(OWNER, &view(false), TRACKED.load(Acquire)) {
                cube_pages::refresh_owner(OWNER)
            }
        }
    } else if CURRENT.state == READY {
        if let Some(t) = now() {
            if t >= NEXT {
                NEXT = t + 180;
                if !cube_pages::satellite::update(OWNER, &view(false), 0) {
                    cube_pages::refresh_owner(OWNER);
                    NEXT = t + 1000;
                }
            }
        } else {
            CURRENT.state = CLOCK;
            cube_pages::refresh_owner(OWNER)
        }
    }
}
unsafe fn start(owner: u32, warm: bool) {
    collect();
    if OWNER != 0 {
        release(owner)
    }
    OWNER = owner;
    if RUNNING.load(Relaxed) {
        CURRENT = end(BUSY, 0, Fix::default());
        return;
    }
    CURRENT = end(SEARCH, 0, Fix::default());
    LAST = 0;
    NEXT = 0;
    PROGRESS.store(0, Relaxed);
    WARM.store(warm, Release);
    EXTENDED.store(warm, Release);
    TRACKED.store(0, Release);
    STOP.store(false, Release);
    DONE.store(false, Release);
    RUNNING.store(true, Release);
    let ret = task::spawn(b"chaos.gnss\0", worker);
    if ret <= 0 {
        RUNNING.store(false, Release);
        CURRENT = end(IO, ret, Fix::default())
    }
}
unsafe fn view(apply: bool) -> View {
    let current = CURRENT;
    let mut v = View {
        state: current.state,
        unit: current.fix.unit,
        raw_lo: current.fix.raw as u32,
        raw_hi: (current.fix.raw >> 32) as u32,
        used: current.fix.used,
        streak: current.fix.streak,
        reason: current.fix.reason,
        detail: current.detail,
        ..View::default()
    };
    if current.state == SEARCH {
        let p = PROGRESS.load(Acquire);
        v.used = p & 255;
        v.streak = (p >> 8) & 15;
        v.reason = (p >> 12) & 15;
        v.unit = (p >> 16) & 15;
        v.detail = (p >> 20) as i32;
    }
    if current.state != READY {
        return v;
    }
    let Some(t) = now() else {
        CURRENT.state = CLOCK;
        v.state = CLOCK;
        return v;
    };
    if t < current.fix.boot || t - current.fix.boot > HOLD_MS {
        CURRENT.state = EXPIRED;
        v.state = EXPIRED;
        return v;
    }
    let Some(epoch) = current.fix.estimate(t, |raw| {
        let x = calendar::gnss_local(raw)?;
        civil_utc(x.year, x.month, x.day, x.hour, x.minute, x.second)
    }) else {
        CURRENT.state = CLOCK;
        v.state = CLOCK;
        return v;
    };
    let Some(local) = calendar::gnss_local(epoch) else {
        CURRENT.state = CLOCK;
        v.state = CLOCK;
        return v;
    };
    let Some(old) = platform::realtime_seconds() else {
        CURRENT.state = CLOCK;
        v.state = CLOCK;
        return v;
    };
    v.year = local.year;
    v.month = local.month;
    v.day = local.day;
    v.hour = local.hour;
    v.minute = local.minute;
    v.second = local.second;
    v.delta = epoch
        .saturating_sub(old)
        .clamp(i32::MIN as i64 + 1, i32::MAX as i64) as i32;
    if apply {
        let rc = if old == epoch {
            0
        } else {
            calendar::gnss_write(epoch)
        };
        v.detail = rc;
        v.state = if rc != 0 {
            WRITE_ERR
        } else if platform::realtime_seconds().is_some_and(|value| value.abs_diff(epoch) <= 1) {
            WRITTEN
        } else {
            VERIFY_ERR
        };
        CURRENT.state = v.state;
        CURRENT.detail = rc;
    }
    v
}
pub(super) unsafe extern "C" fn call(owner: u32, op: u32, out: *mut View, len: u32) -> i32 {
    if !super::is_ui_owner()
        || !cube_pages::callback_owner(owner)
        || super::owner_index(owner).and_then(crate::cube_intake::module_id) != Some(b"gnss_time\0")
    {
        return -13;
    }
    if out.is_null() || !out.is_aligned() || len as usize != mem::size_of::<View>() {
        return -22;
    }
    // Mount is read-only, limited to the owning Cube's render callback.
    // Never let this extension grant an event or write-clock permission.
    if matches!(op, 4 | 5) {
        if !cube_pages::changing_or_rendering_gnss(owner) || (OWNER != 0 && OWNER != owner) {
            return -13;
        }
        let v = view(false);
        let mode = if WARM.load(Acquire) {
            2
        } else {
            u32::from(EXTENDED.load(Acquire))
        };
        return cube_pages::satellite::mount(owner, &v, op == 5, mode, TRACKED.load(Acquire));
    }
    if op != 0 && (!cube_pages::event_owner(owner) || !crate::cube_intake::modules_allowed()) {
        return -13;
    }
    if OWNER != 0 && OWNER != owner {
        return -16;
    }
    match op {
        0 => (),
        1 | 7 => start(owner, op == 7),
        6 => {
            if OWNER != owner
                || CURRENT.state != SEARCH
                || !RUNNING.load(Acquire)
                || DONE.load(Acquire)
            {
                return -11;
            }
            EXTENDED.store(true, Release);
        }
        2 => release(owner),
        3 => {
            if OWNER != owner || CURRENT.state != READY {
                return -11;
            }
        }
        _ => return -22,
    }
    out.write(view(op == 3));
    0
}
