//! One UI-owner consumer. The Cube supplies pixels and hit tests, the
//! adapter retains the DMA-visible frames until the next idle boundary.
use super::*;
use chaos_ui::floating::FanPose;
#[derive(Default, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub(crate) struct Request {
    op: u32,
    value: u32,
    preset: u32,
    x: i32,
    y: i32,
    clock: [u8; 8],
}
pub(crate) type Fan = unsafe extern "C" fn(*const Request, *mut u8) -> u32;
#[repr(align(64))]
struct Frame<const N: usize> {
    descriptor: [u32; 16],
    bytes: [u8; N],
}
impl<const N: usize> Frame<N> {
    const EMPTY: Self = Self {
        descriptor: [0; 16],
        bytes: [0; N],
    };
    unsafe fn draw(&mut self, model: Fan, req: Request, side: u32) -> Option<(u32, *const c_void)> {
        let desc = self.descriptor.as_ptr();
        if self.descriptor[0] != 0 {
            display::home::drop_image(desc as u32);
        }
        let geom = model(&req, self.bytes.as_mut_ptr());
        if geom == 0 || geom > 1023 {
            return None;
        }
        self.descriptor[..7].copy_from_slice(&[
            0x11019,
            (side << 16) | side,
            side * 4,
            N as u32,
            self.bytes.as_ptr() as u32,
            0,
            0,
        ]);
        display::home::clean(self as *const _);
        Some((geom, desc.cast()))
    }
}
static mut BALL: [Frame<16384>; 2] = [const { Frame::EMPTY }; 2];
static mut ARC: [Frame<65536>; 2] = [const { Frame::EMPTY }; 2];
#[derive(Default)]
pub(super) struct State {
    pub model: Option<Fan>,
    ball: Obj,
    band: Obj,
    ball_frame: usize,
    band_frame: usize,
    last: Option<Request>,
    geometry: u32,
    pub mode: u32,
    pub nit: u32,
    pub pending: Option<u32>,
    pub shown: u32,
    pub tapped: Option<u32>,
    pub sliding: bool,
    pub battery_pending: bool,
    pub shot: Option<(u32, bool)>,
    pub gesture: Option<u32>,
}
pub(crate) extern "C" fn fan(owner: u32, model: Option<Fan>) -> i32 {
    unsafe {
        let Some(model) = model else { return -22 };
        if !cube_runtime::valid_handler(owner, model as usize) {
            return -13;
        }
        let Some(d) = (&mut *ptr::addr_of_mut!(DOT)).as_mut() else {
            return -19;
        };
        if d.owner != owner {
            return -13;
        }
        d.fan.model = Some(model);
        d.fan.battery_pending = true;
        0
    }
}
unsafe fn attach(view: &mut Obj, parent: Obj, desc: *const c_void) -> bool {
    if view.is_null() {
        *view = (crate::components::image_backend().create)(parent, desc);
        if view.is_null() {
            return false;
        }
        platform::lvx_object_add_flag(*view, FLOAT);
    } else {
        platform::lv_image_set_src(*view, desc);
    }
    true
}
impl Dot {
    pub(super) unsafe fn hide_band(&mut self) {
        self.fan.band = null_mut();
        self.fan.mode = 0;
        self.fan.last = None;
        self.fan.sliding = false;
        self.fan.gesture = None;
        self.fan.tapped = None;
    }
    pub(super) unsafe fn screen(&mut self, mode: u32, ms: u32) {
        if self.panel.is_null() {
            return;
        }
        self.active_since = ms;
        if self.fan.mode == 0 {
            self.fan.shown = ms
        }
        self.fan.mode = mode;
        self.fan.gesture = None;
        self.fan.sliding = false;
    }
    pub(super) unsafe fn skin(&mut self, ms: u32) {
        let Some(model) = self.fan.model else { return };
        if !platform::p67_transitions::frame_idle() {
            return;
        }
        if self.fan.battery_pending || ms.wrapping_sub(self.last_battery) >= 5000 {
            let next = self.fan.ball_frame ^ 1;
            let req = Request {
                value: display::battery_reading().unwrap_or(101),
                ..Default::default()
            };
            if let Some((_, desc)) = BALL[next].draw(model, req, 64) {
                if attach(&mut self.fan.ball, self.ring.root, desc) {
                    self.ring.show_marks(&crate::components::backend(), false);
                    platform::lv_obj_set_style_bg_opa(self.ring.root, 0, 0);
                    display::scale_corner(self.fan.ball, self.size * 4);
                    align(self.fan.ball, 0, 0);
                    self.fan.ball_frame = next;
                    self.fan.battery_pending = false;
                    self.last_battery = ms;
                }
            }
        }
        if self.fan.mode == 0 || self.panel.is_null() {
            return;
        }
        let mut req = Request {
            op: self.fan.mode,
            value: self.fan.nit,
            preset: self.restore.map_or(3, |t| t.2),
            ..Default::default()
        };
        if self.fan.mode == 1 && self.actions.contains(&0) {
            let mut clock = *b"--:--\0";
            crate::ui::format_clock(&mut clock);
            req.clock[..6].copy_from_slice(&clock);
        }
        let elapsed = ms.wrapping_sub(self.fan.shown);
        if self.fan.last != Some(req) {
            let next = self.fan.band_frame ^ 1;
            let Some((geometry, desc)) = ARC[next].draw(model, req, 128) else {
                self.hide_menu();
                return;
            };
            if !attach(&mut self.fan.band, self.panel, desc) {
                self.hide_menu();
                return;
            }
            self.fan.band_frame = next;
            self.fan.geometry = geometry;
            self.fan.last = Some(req);
        } else if elapsed > 220 && self.fan.shown == 0 {
            return;
        }
        let center = (self.x + self.size / 2, self.y + self.size / 2);
        if let Some(p) = FanPose::at(center, self.fan.geometry, elapsed) {
            display::scale_corner(self.fan.band, p.diameter * 2);
            align(self.fan.band, p.x, p.y);
            display::home::set(self.fan.band as u32, 95, p.opacity as u32);
            if elapsed >= 180 {
                self.fan.shown = 0;
            }
        }
    }
    pub(super) unsafe fn fan_tick(&mut self, ms: u32) {
        if let Some(n) = self.fan.pending.take() {
            let auto = brightness::get_auto();
            if auto < 0 || (auto == 1 && brightness::set_auto(0) < 0) || brightness::set(n) < 0 {
                self.fan.nit = brightness::get().clamp(1, 1200) as u32;
                self.notify("调节失败\0".as_bytes());
            }
        }
        if let Some(zone) = self.fan.tapped.take() {
            match (self.fan.mode, zone) {
                (2 | 3, 3) => self.screen(1, ms),
                (2, i @ 0..=2) => {
                    if self.set_timeout(i) < 0 {
                        self.notify("暂不可用\0".as_bytes());
                    }
                    self.screen(1, ms);
                }
                (1, i @ 0..=2) => match self.actions[i as usize] {
                    0 => {}
                    1 => {
                        let value = brightness::get();
                        if value > 0 {
                            self.fan.nit = value.min(1200) as u32;
                            self.screen(3, ms);
                        } else {
                            self.notify("暂不可用\0".as_bytes());
                        }
                    }
                    3 => self.screen(2, ms),
                    _ => {
                        self.selection = Some(i as usize);
                        self.close = true;
                    }
                },
                (3, 0..=2) => {}
                _ => self.close = true,
            }
        }
    }
    pub(super) unsafe fn shot_tick(&mut self, ms: u32, visible: bool) {
        let Some((start, queued)) = self.fan.shot else {
            return;
        };
        if !visible {
            self.fan.shot = None;
            return;
        }
        if !queued && ms.wrapping_sub(start) < 150 {
            return;
        }
        let ok = if queued {
            if capture::busy() {
                return;
            }
            capture::success()
        } else if capture::shortcut(false) == 0 {
            self.fan.shot = Some((ms, true));
            return;
        } else {
            false
        };
        self.fan.shot = None;
        platform::lv_obj_clear_flag(self.ring.root, platform::LV_OBJ_FLAG_HIDDEN);
        self.notify(if ok {
            "截屏已保存\0".as_bytes()
        } else {
            "截屏失败\0".as_bytes()
        });
    }
}
pub(super) unsafe extern "C" fn event(event: Obj) {
    let Some(d) = (&mut *ptr::addr_of_mut!(DOT)).as_mut() else {
        return;
    };
    let Some(model) = d.fan.model else { return };
    if d.fan.mode == 0
        || platform::motion_event_object(event) != d.panel
        || !cube_runtime::live_owner(d.owner)
    {
        return;
    }
    let code = platform::lv_event_get_code(event);
    if code == 3 || code == 20 {
        d.fan.sliding = false;
        d.fan.gesture = None;
        model(
            &Request {
                op: 9,
                ..Default::default()
            },
            null_mut(),
        );
        return;
    }
    let Some((x, y)) = platform::touch_point(event) else {
        return;
    };
    d.active_since = now();
    let mut req = Request {
        op: 4,
        x,
        y,
        value: d.fan.nit,
        ..Default::default()
    };
    let zone = model(&req, null_mut());
    if code == 1 {
        d.fan.gesture = Some(zone);
        d.fan.sliding = d.fan.mode == 3 && zone < 3;
    }
    if d.fan.sliding {
        req.op = match code {
            1 => 5,
            2 => 6,
            5 => 7,
            8 => 8,
            _ => return,
        };
        let value = model(&req, null_mut());
        if (1..=1200).contains(&value) {
            d.fan.nit = value;
            d.fan.pending = Some(value);
        }
        if code == 8 {
            d.fan.sliding = false;
            d.fan.gesture = None;
        }
    } else if code == 7 && d.fan.gesture.take() == Some(zone) {
        d.fan.tapped = Some(zone);
    }
}
