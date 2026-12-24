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
pub(super) struct Shot {
    start: u32,
    first_pass: bool,
    notify: bool,
}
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
    closing: Option<(u32, u32)>,
    pub tapped: Option<u32>,
    pub sliding: bool,
    pub battery_pending: bool,
    pub shot: Option<Shot>,
    shot_layer: Obj,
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
// The system layer draws before its children. After invalidating the old
// ring bounds we require a new render pass AND a finished display queue.
static mut REDRAWN: Obj = null_mut();
unsafe extern "C" fn redrawn(event: Obj) {
    REDRAWN = platform::motion_event_object(event);
}
impl Dot {
    pub(super) unsafe fn start_shot(&mut self, notify: bool) -> Result<(), i32> {
        let layer = display::layer();
        if layer.is_null() || !display::home::listen(layer as u32, redrawn, 25) {
            return Err(-19);
        }
        self.fan.shot_layer = layer;
        self.grip = None;
        self.selection = None;
        self.fan.pending = None;
        self.hide_menu();
        delete(core::mem::replace(&mut self.toast, null_mut()));
        // CUBE_FAN_SHOW_IN_SCREENSHOT is a read-only preference query.
        let show = self.fan.model.is_some_and(|model| {
            model(
                &Request {
                    op: 10,
                    ..Default::default()
                },
                null_mut(),
            ) == 1
        });
        if show {
            platform::lv_obj_clear_flag(self.ring.root, platform::LV_OBJ_FLAG_HIDDEN);
        } else {
            platform::lvx_object_add_flag(self.ring.root, platform::LV_OBJ_FLAG_HIDDEN);
        }
        self.fan.shot = Some(Shot {
            start: now(),
            first_pass: false,
            notify,
        });
        REDRAWN = null_mut();
        display::home::invalidate(layer as u32);
        Ok(())
    }
    pub(super) unsafe fn stop_observing(&mut self) {
        let layer = core::mem::replace(&mut self.fan.shot_layer, null_mut());
        if !layer.is_null() && layer == display::layer() {
            display::home::unlisten(layer as u32, redrawn);
        }
        REDRAWN = null_mut();
    }

    pub(super) unsafe fn hide_band(&mut self) {
        self.fan.band = null_mut();
        self.fan.mode = 0;
        self.fan.closing = None;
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
        if !display::frame_idle() {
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
        self.pose(elapsed);
        if elapsed >= 180 {
            self.fan.shown = 0;
        }
    }
    pub(super) unsafe fn retract(&mut self, ms: u32) -> bool {
        if self.fan.band.is_null() {
            return false;
        }
        let opened = if self.fan.shown == 0 {
            180
        } else {
            ms.wrapping_sub(self.fan.shown).min(180)
        };
        let (start, from) = *self.fan.closing.get_or_insert((ms, opened));
        let remaining = from.saturating_sub(ms.wrapping_sub(start));
        if remaining == 0 {
            return false;
        }
        self.pose(remaining);
        true
    }
    unsafe fn pose(&self, elapsed: u32) {
        let center = (self.x + self.size / 2, self.y + self.size / 2);
        if let Some(p) = FanPose::at(center, self.fan.geometry, elapsed) {
            display::scale_corner(self.fan.band, p.diameter * 2);
            align(self.fan.band, p.x, p.y);
            display::home::set(self.fan.band as u32, 95, p.opacity as u32);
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
        if !capture::busy() {
            self.finish_shot(visible);
            return;
        }
        let layer = self.fan.shot_layer;
        let Some(shot) = self.fan.shot.as_mut() else {
            return;
        };
        if layer.is_null() || REDRAWN != layer || display::layer() != layer {
            return;
        }
        if !shot.first_pass {
            // A tiled redraw may signal multiple times per frame. Request
            // the second full repaint only on a subsequent idle UI turn.
            if display::frame_idle() {
                shot.first_pass = true;
                REDRAWN = null_mut();
                display::home::invalidate(layer as u32);
            }
            return;
        }
        if ms.wrapping_sub(shot.start) >= 150 && platform::p67_transitions::frame_fence() {
            self.stop_observing();
            capture::frame_ready();
        }
    }
    pub(super) unsafe fn finish_shot(&mut self, feedback: bool) {
        let Some(shot) = self.fan.shot.take() else {
            return;
        };
        self.stop_observing();
        self.visible = display::power() == 2;
        if self.visible {
            platform::lv_obj_clear_flag(self.ring.root, platform::LV_OBJ_FLAG_HIDDEN);
        } else {
            platform::lvx_object_add_flag(self.ring.root, platform::LV_OBJ_FLAG_HIDDEN);
        }
        if feedback && shot.notify && self.visible {
            self.notify(if capture::success() {
                "截屏已保存\0".as_bytes()
            } else {
                "截屏失败\0".as_bytes()
            });
        }
    }
}
// LVGL 9 lv_hit_test_info_t. Reject a miss during the native target
// search, before a PRESSED event is dispatched. LVGL then delivers the
// original press and all following samples to the page under the overlay.
#[repr(C)]
struct Hit {
    point: *const [i32; 2],
    result: u8,
}
pub(super) unsafe extern "C" fn hit_test(event: Obj) {
    if event.is_null() || platform::lv_event_get_code(event) != HIT_TEST {
        return;
    }
    let e = event.cast::<Obj>();
    let target = e.read();
    if target.is_null() || e.add(1).read() != target {
        return;
    }
    let Some(hit) = e.add(4).read().cast::<Hit>().as_mut() else {
        return;
    };
    let Some(&[x, y]) = hit.point.as_ref() else {
        return;
    };
    let Some(d) = (&mut *ptr::addr_of_mut!(DOT)).as_mut() else {
        return;
    };
    if hit.result == 0 || (target != d.panel && target != d.ring.root) {
        return;
    }
    if d.close || d.fan.shot.is_some() || !cube_runtime::live_owner(d.owner) {
        hit.result = 0;
        return;
    }
    let r = d.size / 2;
    let dx = x - d.x - r;
    let dy = y - d.y - r;
    let ball = dx * dx + dy * dy <= r * r;
    if target == d.ring.root {
        // The square corners of the round button must also pass through.
        if !ball {
            hit.result = 0;
        }
        return;
    }
    if ball {
        return;
    }
    let inside = if let Some(model) = d.fan.model {
        // Use the same dock, edge, arc radii and sector gaps as the fan.
        model(
            &Request {
                op: 4,
                x,
                y,
                ..Default::default()
            },
            null_mut(),
        ) < 3
    } else {
        d.buttons.iter().any(|&button| {
            if button.is_null() {
                return false;
            }
            let (left, top, w, h) = display::home::rect(button as u32);
            (left..left + w).contains(&x) && (top..top + h).contains(&y)
        })
    };
    if !inside {
        hit.result = 0;
        // No deletion, input reset or synthesized tap during hit testing.
        // The next UI tick retracts the tray without reclaiming the drag.
        if !d.fan.sliding {
            d.close = true;
        }
    }
}

pub(super) unsafe extern "C" fn event(event: Obj) {
    let Some(d) = (&mut *ptr::addr_of_mut!(DOT)).as_mut() else {
        return;
    };
    let Some(model) = d.fan.model else { return };
    if d.close
        || d.fan.mode == 0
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
