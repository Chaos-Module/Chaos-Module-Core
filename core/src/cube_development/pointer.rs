// SPDX-License-Identifier: Apache-2.0
//! The UI maintenance pass owns activation and retirement. The native input
//! device owns the only high-rate callback, including sensor sampling.
use super::{gyro, MotionHandler, MotionSample, PointerResult};
use crate::{
    components, cube_runtime,
    platform::{
        self,
        watch_display::{self as display, cursor as hw, home},
    },
};
use chaos_ui::{cursor::WristCursor, THEME};
const W: i32 = THEME.screen_w;
const H: i32 = THEME.screen_h;
use core::{ffi::c_void, ptr};

type Obj = *mut c_void;
type Page = ([u32; 4], u32, [u32; 4], i32);
const WAITING: u32 = 1 << 31;
const RETRY: u32 = 2000;
const FRESH: u32 = 160;
#[derive(Clone, Copy)]
struct Subscription {
    owner: u32,
    handler: MotionHandler,
}
struct Device {
    input: u32,
    cursor: WristCursor,
    fd: i32,
    retry: Option<u32>,
    last: u32,
    raw: Option<[u32; 5]>,
    page: Option<Page>,
    serial: u32,
    pressed: bool,
    legacy: Option<(u32, i32, i32, u32)>,
}
static mut ACTIVE: Option<Subscription> = None;
static mut DEVICE: Option<Device> = None;
static mut RETRY_START: Option<u32> = None;
// LV_EVENT_DELETE can be raised synchronously while disposing of the tree.
// The deletion listener may only invalidate this independent identity.
static mut ROOT: Obj = ptr::null_mut();
unsafe extern "C" fn deleted(e: Obj) {
    if !e.is_null() && platform::motion_event_object(e) == ROOT {
        ROOT = ptr::null_mut();
    }
}
fn clock() -> Option<u32> {
    platform::p67_proxy::monotonic_ms().map(|v| v as u32)
}
impl Device {
    unsafe fn start() -> Option<Self> {
        hw::diag::add(hw::diag::START_TRIES, 1);
        hw::diag::set(hw::diag::START_STAGE, 1);
        let Some(cursor) = WristCursor::create(&components::backend(), &hw::BACKEND, display::layer()) else {
            hw::diag::add(hw::diag::START_ERRORS, 1);
            hw::diag::flush();
            return None;
        };
        hw::diag::set(hw::diag::CURSOR_CREATE_OK, 1);
        hw::diag::set(hw::diag::START_STAGE, 2);
        let Some(input) = hw::create(read) else {
            hw::diag::set(hw::diag::START_STAGE, 3);
            hw::diag::add(hw::diag::START_ERRORS, 1);
            hw::diag::flush();
            hw::discard(cursor.root);
            return None;
        };
        hw::diag::set(hw::diag::HW_CREATE_OK, 1);
        hw::diag::set(hw::diag::START_STAGE, 4);
        if !home::listen(cursor.root as u32, deleted, 36) {
            hw::diag::set(hw::diag::START_STAGE, 5);
            hw::diag::add(hw::diag::START_ERRORS, 1);
            hw::diag::flush();
            hw::destroy(input);
            hw::discard(cursor.root);
            return None;
        }
        hw::diag::set(hw::diag::HOME_LISTEN_OK, 1);
        hw::diag::set(hw::diag::START_STAGE, 0x100);
        hw::diag::flush();
        ROOT = cursor.root;
        Some(Self {
            input,
            cursor,
            fd: -1,
            retry: None,
            last: 0,
            raw: None,
            page: None,
            serial: 0,
            pressed: false,
            legacy: None,
        })
    }
    unsafe fn cancel(&mut self) {
        if self.pressed {
            hw::release(self.input);
        }
        self.pressed = false;
        self.legacy = None;
    }
    unsafe fn close(&mut self) {
        self.cancel();
        if self.fd >= 0 {
            platform::fs_close(self.fd);
            self.fd = -1;
        }
        self.raw = None;
        self.page = None;
        self.retry = None;
    }
    unsafe fn park(&mut self) {
        self.close();
        if ROOT == self.cursor.root {
            self.cursor.hide(&components::backend());
        }
    }
    unsafe fn dispose(mut self) {
        self.close();
        hw::destroy(self.input);
        if ROOT == self.cursor.root {
            ROOT = ptr::null_mut();
            hw::discard(self.cursor.root);
        }
    }
    unsafe fn wait(&mut self, handler: MotionHandler, now: u32, disconnect: bool) {
        let was_active = self.page.take().is_some();
        if disconnect {
            self.close();
            self.retry = Some(now);
        }
        self.cancel();
        if was_active {
            handler(
                &MotionSample {
                    ms: now,
                    ..Default::default()
                },
                &mut PointerResult::default(),
            );
        }
        if ROOT == self.cursor.root {
            self.cursor
                .show(&components::backend(), &hw::BACKEND, W / 2, H / 2, 0, false);
        }
    }
    unsafe fn sample(&mut self, now: u32, rotation: i32) -> Result<MotionSample, bool> {
        if self.fd < 0 {
            if self
                .retry
                .is_some_and(|mark| now.wrapping_sub(mark) < RETRY)
            {
                return Err(false);
            }
            self.fd = hw::open();
            if self.fd < 0 {
                return Err(true);
            }
            self.last = now;
            self.retry = None;
        }
        let mut delta = (0, 0);
        let mut backlog = self.raw.is_some() && now.wrapping_sub(self.last) > FRESH;
        match hw::poll(self.fd) {
            hw::Sample::New(packet) => {
                let stamp = hw::timestamp(&packet);
                let prev = self.raw.as_ref().map(hw::timestamp);
                if prev.is_none_or(|old| stamp > old) {
                    if let Some(old) = prev {
                        let us = stamp - old;
                        if us <= 160_000 {
                            let ms = (us as u32 + 500) / 1000;
                            let sign = if rotation == 0 { 1 } else { -1 };
                            delta = (
                                -sign * gyro::axis(packet[3], ms).unwrap_or(0),
                                sign * gyro::axis(packet[2], ms).unwrap_or(0),
                            );
                            hw::diag::set(hw::diag::LAST_DELTA_X, delta.0 as u32);
                            hw::diag::set(hw::diag::LAST_DELTA_Y, delta.1 as u32);
                        }
                    }
                    self.raw = Some(packet);
                    self.last = now;
                }
            }
            hw::Sample::Empty => {}
            hw::Sample::Backlog => {
                self.raw = None;
                backlog = true;
            }
            hw::Sample::Fault => return Err(true),
        }
        let age = now.wrapping_sub(self.last);
        if age >= RETRY {
            return Err(true);
        }
        if backlog || age > FRESH || rotation < 0 {
            return Err(false);
        }
        let raw = self.raw.ok_or(false)?;
        if raw[2..].iter().any(|&v| v & 0x7fff_ffff > 40f32.to_bits()) {
            return Err(false);
        }
        let key = (
            display::cursor_page(),
            crate::navigation::pointer_page(),
            crate::cube_pages::pointer_page(),
            rotation,
        );
        if self.page != Some(key) {
            self.cancel();
            self.serial = self.serial.wrapping_add(1);
            self.page = Some(key);
        }
        Ok(MotionSample {
            ms: now,
            page: self.serial,
            dx: delta.0,
            dy: delta.1,
            contact: {
                hw::diag::add(hw::diag::TOUCHING_CALLS, 1);
                hw::touching(self.input) as u32
            },
            valid: 1,
            raw,
            flipped: rotation as u32,
        })
    }
    unsafe fn frame(&mut self, sub: Subscription) -> hw::Packet {
        let mut packet = hw::Packet::default();
        hw::diag::add(hw::diag::FRAME_CALLS, 1);
        let power = display::power();
        hw::diag::set(hw::diag::POWER_RAW, power as u32);
        let clock_value = clock();
        if let Some(value) = clock_value {
            hw::diag::set(hw::diag::LAST_CLOCK, value);
        } else {
            hw::diag::add(hw::diag::FRAME_CLOCK_NONE, 1);
        }
        let Some(now) = clock_value.filter(|_| power == 2) else {
            if clock_value.is_some() {
                hw::diag::add(hw::diag::FRAME_POWER_NOT2, 1);
            }
            if hw::diag::get(hw::diag::FRAME_CALLS) == 1 {
                hw::diag::flush();
            }
            if self.page.is_some() {
                (sub.handler)(&MotionSample::default(), &mut PointerResult::default());
            }
            self.park();
            hw::cadence(self.input, 1000);
            return packet;
        };
        if !hw::cadence(self.input, 20) {
            hw::diag::add(hw::diag::CADENCE_FAIL, 1);
            hw::diag::flush();
            self.wait(sub.handler, now, true);
            return packet;
        }
        let rotation = platform::rotation::get();
        hw::diag::set(hw::diag::ROTATION, rotation as u32);
        let sample = match self.sample(now, rotation) {
            Ok(sample) => {
                hw::diag::add(hw::diag::SAMPLE_OK, 1);
                hw::diag::add(hw::diag::VALID_SAMPLE_COUNT, 1);
                sample
            }
            Err(disconnect) => {
                if disconnect {
                    hw::diag::add(hw::diag::SAMPLE_DISCONNECT, 1);
                } else {
                    hw::diag::add(hw::diag::SAMPLE_QUIET, 1);
                }
                self.wait(sub.handler, now, disconnect);
                return packet;
            }
        };
        let mut r = PointerResult::default();
        (sub.handler)(&sample, &mut r);
        if ROOT != self.cursor.root || sample.contact != 0 || r.reset != 0 {
            self.cancel();
        }
        if ROOT != self.cursor.root {
            return packet;
        }
        let ready = r.direct != 1 || r.gesture != WAITING;
        let x = r.x.clamp(24, W - 25);
        let y = r.y.clamp(24, H - 25);
        self.cursor.show(
            &components::backend(),
            &hw::BACKEND,
            x,
            y,
            r.progress,
            ready,
        );
        if !ready || sample.contact != 0 || r.reset != 0 {
            self.cancel();
            return packet;
        }
        let (px, py, down) = if r.direct == 1 {
            self.legacy = None;
            (
                r.raw_x.clamp(0, W - 1),
                r.raw_y.clamp(0, H - 1),
                r.down == 1,
            )
        } else {
            if self.legacy.is_none() && (1..=5).contains(&r.gesture) {
                self.legacy = Some((r.gesture, x, y, now));
            }
            let (kind, a, b, start) = self.legacy.unwrap_or((0, x, y, now));
            let p = gyro::point(kind, a, b, now.wrapping_sub(start));
            if !p.2 {
                self.legacy = None;
            }
            p
        };
        (packet.x, packet.y) = (px, py);
        self.pressed = down;
        packet.state = down as u8;
        packet
    }
}

unsafe extern "C" fn read(input: u32, data: Obj) {
    hw::diag::add(hw::diag::READ_CALLS, 1);
    if data.is_null() {
        return;
    }
    let output = data.cast::<hw::Packet>();
    output.write_unaligned(hw::Packet::default());
    let Some(dev) = (&mut *ptr::addr_of_mut!(DEVICE)).as_mut() else {
        hw::diag::add(hw::diag::READ_NO_DEV, 1);
        return;
    };
    if dev.input != input {
        hw::diag::add(hw::diag::READ_BAD_INPUT, 1);
        return;
    }
    let Some(sub) = ACTIVE.filter(|s| ROOT == dev.cursor.root && cube_runtime::live_owner(s.owner))
    else {
        hw::diag::add(hw::diag::READ_PARKED, 1);
        dev.park();
        return;
    };
    hw::diag::add(hw::diag::READ_FRAME_CALLS, 1);
    output.write_unaligned(dev.frame(sub));
}
pub(crate) unsafe fn maintain() {
    hw::diag::add(hw::diag::MAINTAIN_CALLS, 1);
    if ACTIVE.is_some_and(|s| !cube_runtime::live_owner(s.owner)) {
        ACTIVE = None;
    }
    if (&*ptr::addr_of!(DEVICE))
        .as_ref()
        .is_some_and(|d| matches!(ACTIVE, None) || ROOT != d.cursor.root)
    {
        if let Some(dev) = ptr::replace(ptr::addr_of_mut!(DEVICE), None) {
            dev.dispose();
        }
    }
    if matches!(ACTIVE, None) || (&*ptr::addr_of!(DEVICE)).is_some() || display::power() != 2 {
        return;
    }
    let Some(now) = clock() else {
        return;
    };
    if RETRY_START.is_some_and(|at| now.wrapping_sub(at) < RETRY) {
        return;
    }
    DEVICE = Device::start();
    hw::diag::set(hw::diag::MAINTAIN_DEVICE_PRESENT, (&*ptr::addr_of!(DEVICE)).is_some() as u32);
    RETRY_START = (&*ptr::addr_of!(DEVICE)).is_none().then_some(now);
}
pub extern "C" fn motion(owner: u32, handler: Option<MotionHandler>) -> i32 {
    unsafe {
        hw::diag::add(hw::diag::MOTION_CALLS, 1);
        hw::diag::set(hw::diag::ACTIVE_OWNER, owner);
        if handler.is_some() {
            hw::diag::add(hw::diag::MOTION_ENABLE_CALLS, 1);
        } else {
            hw::diag::add(hw::diag::MOTION_DISABLE_CALLS, 1);
        }
        hw::diag::flush();
        if !cube_runtime::service_owner(owner)
            || handler.is_some_and(|f| !cube_runtime::valid_handler(owner, f as usize))
        {
            return -13;
        }
        if ACTIVE.is_some_and(|s| s.owner != owner) {
            return -16;
        }
        // A virtual click may be turning itself off. Quiesce the Cube now,
        // retire the LVGL indev only after its read/dispatch stack has left.
        ACTIVE = handler.map(|handler| Subscription { owner, handler });
        RETRY_START = None;
        if let Some(d) = (&mut *ptr::addr_of_mut!(DEVICE)).as_mut() {
            d.park();
            if handler.is_some() {
                hw::cadence(d.input, 20);
            }
        }
        0
    }
}
