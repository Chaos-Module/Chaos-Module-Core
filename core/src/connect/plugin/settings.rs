//! Schema and UI-owner dispatch. No native setter runs on a radio thread.
use super::{access, protocol::*, Output};
use crate::{brightness, connect::Error, platform, screen_timeout, touch_palm};
use core::sync::atomic::{AtomicI32, AtomicU32, Ordering::*};
struct Setting {
    title: &'static str,
    kind: &'static str,
    min: u32,
    max: u32,
    right: u16,
    read: fn() -> i32,
    write: Option<fn(u32) -> i32>,
}
fn date() -> i32 {
    platform::calendar::now().map_or(-5, |d| (d.month * 100 + d.day) as i32)
}
fn time() -> i32 {
    platform::calendar::now().map_or(-5, |d| (d.hour * 100 + d.minute) as i32)
}
const ITEMS: &[Setting] = &[
    Setting {
        title: "亮度 · 尼特",
        kind: "integer",
        min: 1,
        max: 1200,
        right: MODIFY,
        read: brightness::get,
        write: Some(brightness::set),
    },
    Setting {
        title: "自动亮度",
        kind: "boolean",
        min: 0,
        max: 1,
        right: MODIFY,
        read: brightness::get_auto,
        write: Some(brightness::set_auto),
    },
    Setting {
        title: "自动熄屏 · 秒",
        kind: "integer",
        min: 1,
        max: 2147483,
        right: MODIFY,
        read: || {
            let ms = screen_timeout::get_ms();
            if ms < 1000 {
                -19
            } else {
                ms / 1000
            }
        },
        write: Some(|s| screen_timeout::set_ms(s * 1000)),
    },
    Setting {
        title: "关闭遮盖熄屏",
        kind: "boolean",
        min: 0,
        max: 1,
        right: MODIFY,
        read: touch_palm::get,
        write: Some(touch_palm::set),
    },
    Setting {
        title: "日期 · 月日",
        kind: "monthday",
        min: 101,
        max: 1231,
        right: CLOCK,
        read: date,
        write: Some(|v| platform::calendar::set_date(v / 100, v % 100)),
    },
    Setting {
        title: "时间 · 时分",
        kind: "time",
        min: 0,
        max: 2359,
        right: CLOCK,
        read: time,
        write: Some(|v| platform::calendar::set_time(v / 100, v % 100)),
    },
    Setting {
        title: "屏幕翻转",
        kind: "boolean",
        min: 0,
        max: 1,
        right: 0,
        read: || unsafe { platform::rotation::get() },
        write: None,
    },
    Setting {
        title: "系统日志掩码",
        kind: "integer",
        min: 0,
        max: 255,
        right: 0,
        read: || unsafe { platform::log_mask::current() as i32 },
        write: None,
    },
    Setting {
        title: "省电轮询",
        kind: "boolean",
        min: 0,
        max: 1,
        right: 0,
        read: || crate::cube_runtime::idle_backoff_requested() as i32,
        write: None,
    },
];
pub const COUNT: usize = ITEMS.len();
static VALUES: [AtomicI32; COUNT] = [const { AtomicI32::new(-19) }; COUNT];
static GENERATION: AtomicU32 = AtomicU32::new(1);
static JOB: AtomicU32 = AtomicU32::new(0);
static VALUE: AtomicU32 = AtomicU32::new(0);
static CODE: AtomicI32 = AtomicI32::new(0);
static REV: AtomicU32 = AtomicU32::new(0);
static SAMPLE: AtomicU32 = AtomicU32::new(0);
const RUN: u32 = 1 << 31;
const DONE: u32 = 1 << 30;
pub fn revision() -> u32 {
    REV.load(Acquire)
}
pub fn cancel() {
    JOB.store(0, Release);
    SAMPLE.store(0, Release);
}
pub fn tick() {
    let Some(slot) = access::ONLINE.load(Acquire).checked_sub(1) else {
        return;
    };
    if !access::allowed(slot as usize, READ) {
        return;
    }
    let job = JOB.load(Acquire);
    let apply = job != 0
        && job & (RUN | DONE) == 0
        && JOB
            .compare_exchange(job, job | RUN, AcqRel, Acquire)
            .is_ok();
    if apply {
        let s = &ITEMS[(job & 255) as usize];
        let v = VALUE.load(Acquire);
        let owner = ((job >> 8) & 3) as usize;
        let rc = if access::allowed(owner, READ | s.right)
            && JOB.load(Acquire) == job | RUN
            && (s.min..=s.max).contains(&v)
        {
            s.write.map_or(-13, |f| f(v))
        } else {
            -13
        };
        CODE.store(rc, Release);
    }
    let now = platform::p67_proxy::monotonic_ms().unwrap_or(0) as u32;
    if !apply && SAMPLE.load(Relaxed) != 0 && now.wrapping_sub(SAMPLE.load(Relaxed)) < 1000 {
        return;
    }
    SAMPLE.store(now, Relaxed);
    let mut changed = false;
    for (item, out) in ITEMS.iter().zip(&VALUES) {
        let n = (item.read)();
        changed |= out.swap(n, AcqRel) != n;
    }
    if changed {
        REV.fetch_add(1, Release);
    }
    if apply {
        let _ = JOB.compare_exchange(job | RUN, job | DONE, AcqRel, Acquire);
    }
}
pub fn handle(op: u8, body: &[u8], grants: u16, out: &mut Output) -> Result<(), Error> {
    if op == RESULT && body.is_empty() {
        let job = JOB.load(Acquire);
        if job & DONE == 0 {
            return Err(if job == 0 {
                Error::NotFound
            } else {
                Error::Busy
            });
        }
        return out.bytes(&CODE.load(Acquire).to_le_bytes());
    }
    let (&i, data) = body.split_first().ok_or(Error::Bad)?;
    let item = ITEMS.get(i as usize).ok_or(Error::Bad)?;
    match op {
        SETTINGS if data.is_empty() => {
            out.bytes(&VALUES[i as usize].load(Acquire).to_le_bytes())?;
            out.u32(item.min)?;
            out.u32(item.max)?;
            out.u16(item.right)?;
            out.text(item.kind.as_bytes())?;
            out.text(item.title.as_bytes())
        }
        SET if data.len() == 4 => {
            check(grants, item.right)?;
            if item.write.is_none() {
                return Err(Error::Access);
            }
            let v = u32::from_le_bytes(data.try_into().unwrap());
            if !(item.min..=item.max).contains(&v) {
                return Err(Error::Bad);
            }
            let old = JOB.load(Acquire);
            if old != 0 && old & DONE == 0 {
                return Err(Error::Busy);
            }
            VALUE.store(v, Release);
            let generation = GENERATION.fetch_add(1, Relaxed) & 0x7ffff;
            let owner = access::ONLINE
                .load(Acquire)
                .checked_sub(1)
                .ok_or(Error::Access)?;
            JOB.store(
                (generation << 10) | ((owner as u32) << 8) | i as u32 | (1 << 29),
                Release,
            );
            Ok(())
        }
        _ => Err(Error::Bad),
    }
}
