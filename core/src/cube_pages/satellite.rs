// SPDX-License-Identifier: Apache-2.0
//! GNSS is a normal Chaos page. The shared header, list, readouts, press
//! feedback and motion scheduler own all visual geometry and animation.
//! The Cube chooses operations; no clock I/O takes place while painting.
use super::{c_void, components, platform, ptr, ACTIONS, CLICK, RENDER};
use crate::cube_runtime::gnss::View;
use chaos_ui::{
    motion::Preset,
    ButtonKind::{Primary, Secondary},
    CardReadout, InfoCardSpec,
};
type Obj = *mut c_void;
const NIL: Obj = ptr::null_mut();
const IDLE: u32 = 0;
const SEARCH: u32 = 1;
const READY: u32 = 2;
const OK: u32 = 8;
const WARMED: u32 = 13;
const BEGIN: u16 = 1;
const BACK: u16 = 2;
const CHECK: u16 = 3;
const CONFIRM: u16 = 4;
const EXTEND: u16 = 6;
const WARM: u16 = 7;

#[derive(Clone, Copy)]
struct Line {
    a: [u8; 96],
    n: usize,
}
impl Line {
    fn new(s: &str) -> Self {
        let mut t = Self { a: [0; 96], n: 0 };
        t.add(s);
        t
    }
    fn add(&mut self, s: &str) -> &mut Self {
        let end = self.n + s.len();
        if end < 96 {
            self.a[self.n..end].copy_from_slice(s.as_bytes());
            self.n = end;
        }
        self
    }
    fn num(&mut self, mut x: u32) -> &mut Self {
        let mut d = [0; 10];
        let mut i = 10;
        loop {
            i -= 1;
            d[i] = b'0' + (x % 10) as u8;
            x /= 10;
            if x == 0 {
                break;
            }
        }
        while i < 10 && self.n < 95 {
            self.a[self.n] = d[i];
            self.n += 1;
            i += 1;
        }
        self
    }
    fn two(&mut self, x: u32) -> &mut Self {
        if x < 10 {
            self.add("0");
        }
        self.num(x)
    }
    fn hex(&mut self, x: u32) {
        for i in (0..8).rev() {
            if self.n < 95 {
                self.a[self.n] = b"0123456789ABCDEF"[((x >> (i * 4)) & 15) as usize];
                self.n += 1;
            }
        }
    }
}

impl Line {
    fn bytes(&self) -> &[u8] {
        &self.a[..=self.n]
    }
    fn duration(&mut self, t: u32) -> &mut Self {
        self.num(t / 60).add(":").two(t % 60)
    }
}
fn delta(n: i32) -> Line {
    if n == 0 {
        return Line::new("与手环时间一致");
    }
    let mut d = Line::new(if n > 0 { "手环慢 " } else { "手环快 " });
    let x = n.unsigned_abs();
    if x >= 86400 {
        d.num(x / 86400).add(" 天");
    } else if x >= 3600 {
        d.two(x / 3600)
            .add(":")
            .two(x / 60 % 60)
            .add(":")
            .two(x % 60);
    } else if x >= 60 {
        d.num(x / 60).add("分").num(x % 60).add("秒");
    } else {
        d.num(x).add(" 秒");
    }
    d
}
fn face(v: &View) -> Line {
    let mut s = Line::new("");
    s.two(v.hour).add(":").two(v.minute).add(":").two(v.second);
    s
}
fn date(v: &View) -> Line {
    let mut s = Line::new("");
    s.num(v.year)
        .add("年")
        .num(v.month)
        .add("月")
        .num(v.day)
        .add("日");
    s
}

fn cache_note(code: i32) -> Line {
    let mask = code & 15;
    let mut line = Line::new(match mask {
        0 => "",
        1..=7 => "Airoha · ",
        8 => "C2T · ",
        _ => "",
    });
    if code & 16 != 0 {
        line.add("文件头有变");
    } else if code & 32 != 0 {
        line.add("文件列表有变");
    } else if mask == 0 {
        line.add("未读到星历文件");
    } else {
        line.add("文件头未变");
    }
    line
}
fn error(v: &View, warm: bool) -> (&'static str, Line, Line) {
    let mut extra = Line::new("未修改时间");
    let mut detail = Line::new("");
    let title = match v.state {
        3 => {
            detail.add("请稍后再试");
            "无法订阅 GNSS"
        }
        4 if v.detail == 0 => {
            detail.add("请到室外开阔处");
            "搜星超时"
        }
        4 => {
            detail
                .num(v.detail as u32)
                .add(" 帧 · ")
                .add("状态 ")
                .num(v.reason);
            match v.reason {
                6 => {
                    extra = Line::new("");
                    extra.hex(v.raw_hi);
                    extra.hex(v.raw_lo);
                    "时间未通过校验"
                }
                4 => "定位卫星不足",
                1 => "未收到卫星时间",
                5 => "时间不连续",
                3 => "定位数据已过期",
                _ if warm => "连续定位不足",
                _ => "时间未通过校验",
            }
        }
        5 | 6 => {
            detail.add("返回值 ").num(v.detail.unsigned_abs());
            if v.state == 6 {
                "定位格式不匹配"
            } else {
                "定位读取失败"
            }
        }
        7 => {
            detail.add("请重新搜星");
            "卫星时间已过期"
        }
        9 | 10 => {
            detail.add("请核对手环时间");
            extra = Line::new("不要重复写入");
            if v.state == 9 {
                "写入返回错误"
            } else {
                "回读不一致"
            }
        }
        11 => {
            detail.add("请稍后重试");
            "正在结束上次搜星"
        }
        _ => {
            detail.add("请检查日期和时区");
            "无法读取系统时钟"
        }
    };
    (title, detail, extra)
}

struct Scene {
    owner: u32,
    state: u32,
    mode: u32,
    confirm: bool,
    time: Obj,
    date: Obj,
    diff: Obj,
    hms: u32,
    day: u32,
    delta: i32,
    first: CardReadout,
    second: CardReadout,
    elapsed: i32,
    used: u32,
    streak: u32,
    tracked: u32,
}
static mut SCENE: Option<Scene> = None;
pub(super) unsafe fn detach() -> bool {
    // Motion tracks are scoped to their native parent by Core's forget_tree.
    ptr::replace(ptr::addr_of_mut!(SCENE), None).is_some()
}
unsafe fn text_reveal(o: Obj, remaining: i32) {
    platform::text_opacity(o, (255 - remaining).clamp(0, 255) as u8);
}
unsafe fn reveal(o: Obj, parent: Obj) {
    crate::motion::register(o, parent);
    crate::motion::enter(o, 135, Preset::Text, text_reveal);
}
fn stamp(v: &View) -> u32 {
    (v.hour * 60 + v.minute) * 60 + v.second
}
impl Scene {
    unsafe fn refresh_time(&mut self, v: &View) {
        let t = stamp(v);
        if t != self.hms {
            self.hms = t;
            platform::lvx_label_set_text(self.time, face(v).a.as_ptr());
            // Gentle emphasis on the changing label only, not on the whole card.
            crate::motion::enter(self.time, 48, Preset::Text, text_reveal);
        }
        if self.day != v.day {
            self.day = v.day;
            platform::lvx_label_set_text(self.date, date(v).a.as_ptr());
        }
        if !self.confirm && self.delta != v.delta {
            self.delta = v.delta;
            platform::lvx_label_set_text(self.diff, delta(v.delta).a.as_ptr());
        }
    }
    unsafe fn progress(&mut self, v: &View, tracked: u32) {
        let overlay = crate::ui::overlay_backend();
        let warm = self.mode == 2;
        if self.elapsed != v.detail {
            self.elapsed = v.detail;
            let limit = if self.mode == 0 { 120 } else { 600 };
            let used = (v.detail.max(0) as u32).min(limit);
            let mut t = Line::new("已用 ");
            t.duration(used).add(" / ").duration(limit);
            chaos_ui::update_readout(
                &overlay,
                self.first,
                t.bytes(),
                chaos_ui::usage_percent(used, limit),
            );
        }
        if self.used != v.used || self.streak != v.streak || self.tracked != tracked {
            self.used = v.used;
            self.streak = v.streak;
            self.tracked = tracked;
            let mut t = Line::new("");
            let percent = if warm {
                t.num(v.used).add(" 颗 · ").duration(tracked).add(" / 2:00");
                chaos_ui::usage_percent(tracked.min(120), 120)
            } else {
                t.num(v.used)
                    .add(" 颗卫星 · ")
                    .num(v.streak.min(3))
                    .add("/3 帧");
                chaos_ui::usage_percent(v.streak.min(3), 3)
            };
            chaos_ui::update_readout(&overlay, self.second, t.bytes(), percent);
        }
    }
}
pub(crate) unsafe fn update(owner: u32, v: &View, tracked: u32) -> bool {
    let Some(p) = (&mut *ptr::addr_of_mut!(SCENE)).as_mut() else {
        return false;
    };
    if p.owner != owner
        || p.state != v.state
        || !super::visible_owner(owner)
        || super::pending_redraw()
    {
        return false;
    }
    match p.state {
        SEARCH => p.progress(v, tracked),
        READY => p.refresh_time(v),
        _ => return false,
    }
    true
}

type Pair = (&'static str, u16, &'static str, u16);
fn rows(v: &View, confirm: bool, warm: bool) -> ([(Line, Line); 2], Option<Pair>) {
    let mut stars = Line::new("");
    stars.num(v.used).add(" 颗卫星参与定位");
    match v.state {
        IDLE => (
            [
                (Line::new("开始搜星"), Line::new("在开阔处将表盘朝上")),
                (Line::new("定位预热"), Line::new("久未定位时使用")),
            ],
            None,
        ),
        READY if confirm => (
            [
                (face(v), date(v)),
                (Line::new("确认校时？"), Line::new("将更改手环时间")),
            ],
            Some(("确认校时\0", CONFIRM, "取消\0", BACK)),
        ),
        READY => (
            [(face(v), date(v)), (delta(v.delta), stars)],
            Some(("取消\0", BACK, "校准时间\0", CHECK)),
        ),
        OK => (
            [
                (Line::new("校时完成"), Line::new("已核对手环时间")),
                (Line::new("定位结果"), stars),
            ],
            Some(("重新搜星\0", BEGIN, "完成\0", BACK)),
        ),
        WARMED => (
            [
                (Line::new("预热完成"), Line::new("已连续定位 2 分钟")),
                (Line::new("辅助星历"), cache_note(v.detail)),
            ],
            Some(("开始搜星\0", BEGIN, "完成\0", BACK)),
        ),
        _ => {
            let (title, line, extra) = error(v, warm);
            let why = if v.reason == 6 && v.state == 4 {
                "时间字段"
            } else {
                "校时状态"
            };
            (
                [(Line::new(title), line), (Line::new(why), extra)],
                Some((
                    "返回\0",
                    BACK,
                    "再试一次\0",
                    if warm { WARM } else { BEGIN },
                )),
            )
        }
    }
}
pub(crate) unsafe fn mount(owner: u32, v: &View, confirm: bool, mode: u32, tracked: u32) -> i32 {
    let Some(frame) = (&mut *ptr::addr_of_mut!(RENDER))
        .as_mut()
        .filter(|r| r.owner == owner && r.count == 0)
    else {
        return -13;
    };
    detach();
    let b = components::backend();
    let root = frame.content;
    let blank = CardReadout {
        value: NIL,
        progress: NIL,
    };
    let mut p = Scene {
        owner,
        state: v.state,
        mode,
        confirm,
        time: NIL,
        date: NIL,
        diff: NIL,
        hms: stamp(v),
        day: v.day,
        delta: v.delta,
        first: blank,
        second: blank,
        elapsed: -1,
        used: u32::MAX,
        streak: 0,
        tracked: 0,
    };
    let pair = if v.state == SEARCH {
        let overlay = crate::ui::overlay_backend();
        let warm = mode == 2;
        for (i, caption) in [
            if warm {
                "定位预热\0"
            } else {
                "正在搜星\0"
            },
            if warm {
                "连续定位\0"
            } else {
                "时间校验\0"
            },
        ]
        .iter()
        .enumerate()
        {
            let r =
                chaos_ui::home_readout_card(&b, &overlay, root, frame.y, caption.as_bytes(), true);
            if r.value.is_null() || r.progress.is_null() {
                return -12;
            }
            if i == 0 {
                p.first = r
            } else {
                p.second = r
            }
            frame.y += chaos_ui::home_readout_height(true) + 12;
        }
        p.progress(v, tracked);
        if mode == 0 {
            Some(("取消\0", BACK, "延长搜星\0", EXTEND))
        } else {
            let cancel = chaos_ui::button(
                &b,
                root,
                chaos_ui::ButtonSpec::new(frame.y, Secondary, "取消\0".as_bytes()),
                CLICK[0],
            );
            if cancel.obj.is_null() || cancel.label.is_null() {
                return -12;
            }
            ACTIONS[0] = Some(BACK);
            frame.count = 1;
            frame.y += chaos_ui::THEME.btn_h + 7;
            None
        }
    } else {
        let (cards, pair) = rows(v, confirm, mode == 2);
        for (i, (title, value)) in cards.iter().enumerate() {
            let choice = v.state == IDLE;
            let Some((card, h)) = chaos_ui::wrapping_info_card(
                &b,
                root,
                InfoCardSpec {
                    y: frame.y,
                    title: title.bytes(),
                    value: value.bytes(),
                },
                choice.then_some(CLICK[i]),
            ) else {
                return -12;
            };
            if card.surface.is_null() || card.title.is_null() || card.value.is_null() {
                return -12;
            }
            if choice {
                ACTIONS[i] = Some(if i == 0 { BEGIN } else { WARM });
                frame.count += 1;
            }
            if i == 0 {
                p.time = card.title;
                p.date = card.value
            } else {
                p.diff = card.title
            }
            reveal(card.title, card.surface);
            reveal(card.value, card.surface);
            frame.y += h + 10;
        }
        pair
    };
    if let Some((left, a, right, d)) = pair {
        // The second confirmation must not share the first tap's hit target.
        let kinds = if a == CONFIRM {
            [Primary, Secondary]
        } else {
            [Secondary, Primary]
        };
        let buttons = chaos_ui::styled_action_pair(
            &b,
            root,
            frame.y,
            [left.as_bytes(), right.as_bytes()],
            kinds,
            [Some(CLICK[0]), Some(CLICK[1])],
        );
        if buttons.iter().any(|b| b.obj.is_null() || b.label.is_null()) {
            return -12;
        }
        ACTIONS[0] = Some(a);
        ACTIONS[1] = Some(d);
        frame.count = 2;
        frame.y += 81;
    }
    SCENE = Some(p);
    0
}
