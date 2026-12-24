//! UI-thread overlay driver. LVGL events only queue commands. Ownership and
//! callback lifetime are rechecked on the UI timer before dispatch.
use super::capture;
use crate::{
    brightness, cube_runtime,
    platform::{self, watch_display as display},
    screen_timeout,
};
use chaos_ui::floating::{chip, surface, Ring};
use core::{
    ffi::c_void,
    ptr::{self, null_mut},
};

type Obj = *mut c_void;
type Choose = unsafe extern "C" fn(u32);
pub(crate) type Dock = unsafe extern "C" fn(i32, i32) -> u32;
static mut SAVING: u32 = 0;
pub(crate) unsafe fn saving(owner: u32) -> bool {
    owner != 0 && SAVING == owner
}
const LABELS: [&str; 9] = [
    "显示时间\0",
    "亮度\0",
    "截屏\0",
    "常亮\0",
    "回到表盘\0",
    "震动开关\0",
    "自动亮度\0",
    "录屏开关\0",
    "屏幕翻转\0",
];
mod fan;
pub(crate) use fan::{fan, Fan};
const INTERVALS: [u32; 3] = [300_000, 600_000, 900_000];
const W: i32 = chaos_ui::THEME.screen_w;
const H: i32 = chaos_ui::THEME.screen_h;
const FLOAT: u32 = 1 << 18;
const PRESS_LOCK: u32 = 1 << 13;
const ADV_HITTEST: u32 = 1 << 16;
// P65 does not have the rotary event. P67 v4 uses the platform event map.
const HIT_TEST: u32 = if cfg!(chaos_p65) { 18 } else { 19 };
struct Dot {
    owner: u32,
    choose: Choose,
    actions: [u32; 3],
    ring: Ring,
    timer: Obj,
    panel: Obj,
    buttons: [Obj; 3],
    size: i32,
    x: i32,
    y: i32,
    grip: Option<(i32, i32, i32, i32)>,
    dragged: bool,
    pressed_at: u32,
    released: bool,
    target: Option<(i32, i32)>,
    dock: Option<Dock>,
    visible: bool,
    open: bool,
    close: bool,
    selection: Option<usize>,
    last_battery: u32,
    active_since: u32,
    toast: Obj,
    toast_at: u32,
    restore: Option<(u32, u32, u32)>,
    fan: fan::State,
}
static mut DOT: Option<Dot> = None;
static mut DISPATCH: Option<(u32, u32)> = None;

unsafe fn delete(obj: Obj) {
    if !obj.is_null() {
        crate::motion::forget_tree(obj);
        platform::lvx_object_delete(obj);
    }
}
unsafe fn align(obj: Obj, x: i32, y: i32) {
    platform::lvx_object_align(obj, platform::LV_ALIGN_TOP_LEFT, x, y);
}
unsafe fn listen(obj: Obj, f: unsafe extern "C" fn(Obj), code: u32) {
    platform::lv_obj_add_event_cb(obj, f as *const () as *const c_void, code, null_mut());
}
fn now() -> u32 {
    unsafe { platform::motion_milliseconds().unwrap_or(0) }
}
impl Dot {
    unsafe fn place(&mut self) {
        self.x = self.x.clamp(2, W - 2 - self.size);
        self.y = self.y.clamp(12, H - 12 - self.size);
        align(self.ring.root, self.x, self.y);
    }
    fn release_timeout(&mut self) -> i32 {
        if let Some((old, _, preset)) = self.restore {
            if screen_timeout::get_ms() == INTERVALS[preset as usize] as i32 {
                let rc = screen_timeout::set_ms(old);
                if rc < 0 {
                    return rc;
                }
            }
            self.restore = None;
        }
        0
    }
    fn set_timeout(&mut self, preset: u32) -> i32 {
        if preset >= 3 {
            return -22;
        }
        let current = screen_timeout::get_ms();
        let mut old = current;
        if let Some((prior, _, active)) = self.restore {
            if current == INTERVALS[active as usize] as i32 {
                if preset == active {
                    return self.release_timeout();
                }
                old = prior as i32;
            } else {
                self.restore = None;
            }
        }
        if old <= 0 {
            return -19;
        }
        let rc = screen_timeout::set_ms(INTERVALS[preset as usize]);
        if rc == 0 {
            self.restore = Some((old as u32, now(), preset));
        }
        rc
    }
    unsafe fn hide_menu(&mut self) {
        if !self.panel.is_null() {
            display::home::invalidate(self.panel as u32);
        }
        self.hide_band();
        self.open = false;
        self.close = false;
        self.buttons = [null_mut(); 3];
        delete(core::mem::replace(&mut self.panel, null_mut()));
    }
    unsafe fn menu(&mut self, ms: u32) {
        self.hide_menu();
        let b = crate::components::backend();
        let parent = surface(&b, display::layer(), W, H, 0, 0, false);
        if parent.is_null() {
            return;
        }
        self.panel = parent;
        self.active_since = ms;
        if !platform::subscribe(parent, fan::hit_test as *const () as _, HIT_TEST, null_mut()) {
            self.hide_menu();
            return;
        }
        platform::lvx_object_add_flag(parent, FLOAT | ADV_HITTEST | platform::LV_OBJ_FLAG_CLICKABLE);
        platform::lv_obj_set_style_bg_opa(parent, 0, 0);
        align(parent, 0, 0);
        if self.fan.model.is_some() {
            platform::lvx_object_add_flag(parent, PRESS_LOCK);
            for code in [1, 2, 3, 5, 7, 8, 20] {
                listen(parent, fan::event, code);
            }
            self.screen(1, ms);
            return;
        }
        listen(parent, menu_event, 7);
        let y = (self.y + self.size / 2 - 98).clamp(28, H - 224);
        for i in 0..3 {
            let action = self.actions[i];
            let title = if action == 7 && capture::recording() {
                "停止录屏\0"
            } else if action == 3 && self.restore.is_some() {
                "关闭常亮\0"
            } else {
                LABELS[action as usize]
            };
            let child = chip(&b, parent, title.as_bytes(), 144, true);
            if child.is_null() {
                self.hide_menu();
                return;
            }
            self.buttons[i] = child;
            let offset = if i == 1 { 24 } else { 0 };
            let x = if self.x * 2 + self.size < W {
                self.size + 14 + offset
            } else {
                W - 158 - self.size - offset
            };
            align(child, x, y + 68 * i as i32);
            listen(child, menu_event, 7);
        }
    }
    unsafe fn notify(&mut self, text: &[u8]) {
        delete(self.toast);
        self.toast = chip(
            &crate::components::backend(),
            display::layer(),
            text,
            172,
            false,
        );
        if !self.toast.is_null() {
            platform::lvx_object_add_flag(self.toast, FLOAT);
            align(self.toast, (W - 172) / 2, (H - 60) / 2);
            self.toast_at = now();
        }
    }
    unsafe fn update(&mut self, ms: u32) -> Option<(u32, Choose, usize)> {
        let visible = display::power() == 2;
        // Hold the chosen visibility across power changes until the worker
        // has consumed the frame (including cover-to-capture).
        if self.fan.shot.is_some() {
            self.shot_tick(ms, visible);
        }
        if self.fan.shot.is_none() && visible != self.visible {
            self.visible = visible;
            if visible {
                platform::lv_obj_clear_flag(self.ring.root, platform::LV_OBJ_FLAG_HIDDEN);
            } else {
                platform::lvx_object_add_flag(self.ring.root, platform::LV_OBJ_FLAG_HIDDEN);
                self.grip = None;
                self.selection = None;
                self.hide_menu();
            }
        }
        if !self.toast.is_null() && (!visible || ms.wrapping_sub(self.toast_at) > 1200) {
            delete(core::mem::replace(&mut self.toast, null_mut()));
        }
        if self.restore.is_some_and(|(_, start, preset)| {
            !visible
                || ms.wrapping_sub(start) >= INTERVALS[preset as usize]
                || screen_timeout::get_ms() != INTERVALS[preset as usize] as i32
        }) {
            self.release_timeout();
        }
        if !visible || self.fan.shot.is_some() {
            self.fan.pending = None;
            return None;
        }
        if self.grip.is_none() {
            let (x, y) = self.target.unwrap_or((
                if self.x * 2 + self.size < W {
                    2
                } else {
                    W - 2 - self.size
                },
                self.y,
            ));
            let step = |d: i32| d.signum() * ((d.abs() + 2) / 3);
            if self.x != x || self.y != y {
                self.x += step(x - self.x);
                self.y += step(y - self.y);
                self.place();
            }
        }
        if self.fan.model.is_some() {
            self.fan_tick(ms);
        } else if ms.wrapping_sub(self.last_battery) >= 5000 {
            self.ring
                .draw(&crate::components::backend(), self.size, display::battery());
            self.last_battery = ms;
        }
        if self.close || (!self.panel.is_null() && ms.wrapping_sub(self.active_since) > 6000) {
            self.close = true;
            // A still must never sample an intermediate arc pose.
            let screenshot = self.selection.is_some_and(|i| self.actions[i] == 2);
            if !screenshot && self.retract(ms) {
                return None;
            }
            self.hide_menu();
        } else if self.open {
            self.menu(ms);
        }
        if self.fan.model.is_some() {
            self.skin(ms);
        }
        self.selection.take().map(|i| (self.owner, self.choose, i))
    }
}
unsafe extern "C" fn menu_event(event: Obj) {
    let Some(d) = (&mut *ptr::addr_of_mut!(DOT)).as_mut() else {
        return;
    };
    if d.close {
        return;
    }
    let target = platform::motion_event_object(event);
    d.selection = d.buttons.iter().position(|&o| o == target);
    d.close = true;
}
unsafe extern "C" fn ring_event(event: Obj) {
    let Some(d) = (&mut *ptr::addr_of_mut!(DOT)).as_mut() else {
        return;
    };
    if !d.panel.is_null() || d.fan.shot.is_some() {
        return;
    }
    match platform::lv_event_get_code(event) {
        1 => {
            d.dragged = false;
            d.pressed_at = now();
            d.grip = platform::touch_point(event).map(|(x, y)| (x, y, d.x, d.y));
        }
        2 => {
            if let (Some((x, y)), Some((px, py, ox, oy))) = (platform::touch_point(event), d.grip) {
                d.dragged |= now().wrapping_sub(d.pressed_at) >= 450
                    && (x - px).abs().max((y - py).abs()) >= 5;
                if d.dragged {
                    d.x = ox + x - px;
                    d.y = oy + y - py;
                    d.place();
                }
            }
        }
        3 => {
            d.dragged = true;
            d.grip = None;
        }
        7 => {
            if !d.dragged {
                d.open = true;
            }
        }
        8 => {
            d.released = d.grip.is_some() && d.dragged;
            d.grip = None;
        }
        _ => {}
    }
}
unsafe extern "C" fn tick(timer: Obj) {
    let Some(d) = (&mut *ptr::addr_of_mut!(DOT)).as_mut() else {
        return;
    };
    if timer != d.timer {
        return;
    }
    if !cube_runtime::live_owner(d.owner) {
        return;
    }
    if d.released {
        d.released = false;
        if let Some(release) = d.dock {
            if cube_runtime::live_owner(d.owner) {
                SAVING = d.owner;
                let anchor = release(d.x, d.y);
                SAVING = 0;
                d.target = unpack(anchor, d.size);
            }
        }
    }
    let Some((o, choose, i)) = d.update(now()) else {
        return;
    };
    if !cube_runtime::live_owner(o) {
        return;
    }
    DISPATCH = Some((o, d.actions[i]));
    choose(i as u32);
    DISPATCH = None;
}

fn unpack(point: u32, size: i32) -> Option<(i32, i32)> {
    let x = (point & 65535) as i32;
    let y = (point >> 16) as i32;
    ((2..=W - 2 - size).contains(&x) && (12..=H - 12 - size).contains(&y)).then_some((x, y))
}
pub extern "C" fn dock(o: u32, point: u32, cb: Option<Dock>) -> i32 {
    unsafe {
        let Some(callback) = cb else {
            return -22;
        };
        if !cube_runtime::valid_handler(o, callback as usize) {
            return -13;
        }
        let Some(d) = (&mut *ptr::addr_of_mut!(DOT)).as_mut() else {
            return -19;
        };
        if d.owner != o {
            return -13;
        }
        let Some((x, y)) = unpack(point, d.size) else {
            return -22;
        };
        d.dock = cb;
        d.target = Some((x, y));
        d.x = x;
        d.y = y;
        d.place();
        0
    }
}
pub extern "C" fn slots(o: u32, top: u32, middle: u32, bottom: u32) -> i32 {
    unsafe {
        if !cube_runtime::service_owner(o) {
            return -13;
        }
        let Some(d) = (&mut *ptr::addr_of_mut!(DOT)).as_mut() else {
            return -19;
        };
        if d.owner != o {
            return -13;
        }
        if top > 8 || middle > 8 || bottom > 8 || top == middle || top == bottom || middle == bottom
        {
            return -22;
        }
        d.actions = [top, middle, bottom];
        d.selection = None;
        d.hide_menu();
        0
    }
}
pub extern "C" fn overlay(o: u32, size: u32, alpha: u32, cb: Option<Choose>) -> i32 {
    unsafe {
        if !cube_runtime::service_owner(o) {
            return -13;
        }
        let state = &mut *ptr::addr_of_mut!(DOT);
        if state.as_ref().is_some_and(|d| d.owner != o) {
            return -16;
        }
        if size == 0 {
            if let Some(d) = state.as_mut() {
                let rc = d.release_timeout();
                if rc < 0 {
                    return rc;
                }
            }
            if let Some(mut d) = state.take() {
                platform::lv_timer_del(d.timer);
                d.stop_observing();
                d.hide_menu();
                delete(d.toast);
                delete(d.ring.root);
            }
            return 0;
        }
        let Some(choose) = cb else {
            return -22;
        };
        if !cube_runtime::valid_handler(o, choose as usize) {
            return -13;
        }
        if !(32..=72).contains(&size) || !(1..=100).contains(&alpha) {
            return -22;
        }
        let size = size as i32;
        let b = crate::components::backend();
        if state.is_none() {
            let Some(ring) = Ring::create(&b, display::layer(), size, true) else {
                return -12;
            };
            let timer = platform::lv_timer_create(tick, 33, null_mut());
            if timer.is_null() {
                delete(ring.root);
                return -12;
            }
            if !platform::subscribe(ring.root, fan::hit_test as *const () as _, HIT_TEST, null_mut()) {
                platform::lv_timer_del(timer);
                delete(ring.root);
                return -12;
            }
            platform::lvx_object_add_flag(ring.root, FLOAT | PRESS_LOCK | ADV_HITTEST);
            for code in [1, 2, 3, 7, 8] {
                listen(ring.root, ring_event, code);
            }
            *state = Some(Dot {
                owner: o,
                choose,
                actions: [0, 3, 1],
                ring,
                timer,
                panel: null_mut(),
                buttons: [null_mut(); 3],
                size,
                x: W - 2 - size,
                y: (H - size) / 2,
                grip: None,
                dragged: false,
                pressed_at: 0,
                released: false,
                target: None,
                dock: None,
                visible: true,
                open: false,
                close: false,
                selection: None,
                last_battery: now(),
                active_since: 0,
                toast: null_mut(),
                toast_at: 0,
                restore: None,
                fan: fan::State::default(),
            });
        }
        if let Some(d) = state.as_mut() {
            d.choose = choose;
            d.size = size;
            d.fan.battery_pending = true;
            d.ring.draw(&b, size, display::battery());
            platform::lv_obj_set_style_bg_opa(d.ring.root, (alpha * 255 / 100) as u8, 0);
            d.place();
        }
        0
    }
}
pub(super) unsafe fn prepare_still(notify: bool) -> Result<bool, i32> {
    let Some(d) = (&mut *ptr::addr_of_mut!(DOT)).as_mut() else {
        return Ok(false);
    };
    if !cube_runtime::live_owner(d.owner) || d.fan.shot.is_some() {
        return Err(-16);
    }
    d.start_shot(notify)?;
    Ok(true)
}

pub(super) unsafe fn cancel_still() {
    if let Some(d) = (&mut *ptr::addr_of_mut!(DOT)).as_mut() {
        d.finish_shot(false);
    }
}

pub extern "C" fn shortcut(o: u32, action: u32) -> i32 {
    unsafe {
        if !cube_runtime::is_ui_owner() || DISPATCH != Some((o, action)) {
            return -13;
        }
        DISPATCH = None;
        let Some(d) = (&mut *ptr::addr_of_mut!(DOT)).as_mut() else {
            return -19;
        };
        if o != d.owner {
            return -13;
        }
        let rc = match action {
            0 => {
                let mut clock = *b"--:--\0";
                if crate::ui::format_clock(&mut clock) {
                    d.notify(&clock);
                    0
                } else {
                    -19
                }
            }
            1 => {
                let current = brightness::get();
                if current < 0 {
                    current
                } else {
                    brightness::set(if current < 600 { 1200 } else { 400 })
                }
            }
            2 => capture::shortcut(false),
            3 => d.set_timeout(0),
            4 => display::return_home(),
            5 => display::toggle_mute(),
            6 => {
                let auto = brightness::get_auto();
                if auto < 0 {
                    auto
                } else {
                    brightness::set_auto((auto == 0) as u32)
                }
            }
            7 => capture::shortcut(true),
            8 => {
                let current = platform::rotation::get();
                if current < 0 {
                    current
                } else {
                    cube_runtime::apply_screen_flip(o, (current == 0) as u32)
                }
            }
            _ => -22,
        };
        if let Some(dot) = (&mut *ptr::addr_of_mut!(DOT))
            .as_mut()
            .filter(|d| d.owner == o)
        {
            if rc < 0 {
                dot.notify("暂不可用\0".as_bytes());
            } else if action == 3 {
                dot.notify(if dot.restore.is_some() {
                    "常亮 5 分钟\0".as_bytes()
                } else {
                    "已恢复\0".as_bytes()
                });
            }
        }
        rc
    }
}
