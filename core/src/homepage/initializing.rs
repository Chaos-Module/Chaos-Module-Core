//! Cube startup: one retained tree, updated by the existing UI poll.
use crate::{components, cube_intake::startup::Progress, platform, ui};
use chaos_ui::{ButtonKind, ButtonSpec, LabelSpec, THEME};
use core::ffi::c_void;

type Obj = *mut c_void;
const FINISH_MS: u32 = 350;
const STALL_MS: u32 = 30_000;

pub(super) struct Page {
    status: Obj,
    bar: Obj,
    percent: Obj,
    action: Obj,
    last: Option<Progress>,
    changed_at: Option<u32>,
    ticks: u16,
    pub(super) can_continue: bool,
}

fn percent_text(value: u8) -> [u8; 5] {
    match value {
        0..=9 => [b'0' + value, b'%', 0, 0, 0],
        10..=99 => [b'0' + value / 10, b'0' + value % 10, b'%', 0, 0],
        _ => *b"100%\0",
    }
}

// One short, centred line. Never split a long UTF-8 module name at the bezel.
fn loading_text<'a>(name: &[u8], out: &'a mut [u8; 40]) -> &'a [u8] {
    let prefix = "正在加载".as_bytes();
    let Some(text) = name
        .strip_suffix(&[0])
        .and_then(|n| core::str::from_utf8(n).ok())
        .filter(|s| !s.is_empty() && s.chars().count() <= 8 && s.len() + prefix.len() < out.len())
    else {
        return "正在加载模块\0".as_bytes();
    };
    out[..prefix.len()].copy_from_slice(prefix);
    let end = prefix.len() + text.len();
    out[prefix.len()..end].copy_from_slice(text.as_bytes());
    out[end] = 0;
    &out[..=end]
}

impl Page {
    pub(super) unsafe fn mount(root: Obj, on_continue: unsafe extern "C" fn(Obj)) -> Option<Self> {
        if root.is_null() {
            return None;
        }
        let b = components::backend();
        let offset = (THEME.screen_h - 480) / 2;
        let line = |y, size, color| {
            chaos_ui::label(
                &b,
                root,
                LabelSpec {
                    centered: true,
                    y: offset + y,
                    size,
                    color,
                    ..Default::default()
                },
            )
        };
        ui::add_image(
            root,
            crate::app::LAUNCHER_ICON,
            (THEME.screen_w - 112) / 2,
            offset + 76,
        );
        let percent = line(211, 40, THEME.text);
        let status = line(310, THEME.font_clock, THEME.text_dim);
        let (width, height) = if cfg!(chaos_p65) {
            (THEME.card_w - 40, 13)
        } else {
            (THEME.screen_w - 96, 10)
        };
        let bar = (ui::overlay_backend().progress_create)(
            root,
            (THEME.screen_w - width) / 2,
            offset + 279,
            width,
            height,
        );
        if !bar.is_null() {
            #[cfg(not(chaos_p65))]
            platform::lv_obj_set_style_bg_color(bar, THEME.accent, 0x20000);
            #[cfg(chaos_p65)]
            (b.object_set_bg)(bar, THEME.accent);
        }
        let action = chaos_ui::button(
            &b,
            root,
            ButtonSpec::new(offset + 376, ButtonKind::Secondary, "进入首页\0".as_bytes()),
            on_continue,
        )
        .obj;
        if status.is_null() || percent.is_null() || action.is_null() {
            return None;
        }
        (b.object_add_flag)(action, chaos_ui::FLAG_HIDDEN);
        Some(Self {
            status,
            bar,
            percent,
            action,
            last: None,
            changed_at: None,
            ticks: 0,
            can_continue: false,
        })
    }

    // True requests a transition on the UI owner, never in the click callback.
    pub(super) unsafe fn paint(&mut self, p: Progress, name: &[u8], now: Option<u32>) -> bool {
        if p.total == 0 {
            return true;
        }
        let changed = self.last != Some(p);
        if changed {
            self.last = Some(p);
            self.changed_at = now;
            self.ticks = 0;
        } else {
            self.ticks = self.ticks.saturating_add(1);
        }
        let elapsed = match (now, self.changed_at) {
            (Some(t), Some(start)) => t.wrapping_sub(start),
            _ => u32::from(self.ticks) * 150,
        };
        let complete = p.ready == p.total;
        if complete && elapsed >= FINISH_MS {
            return true;
        }
        let failed = !complete && p.next.is_none();
        let stalled = !complete && elapsed >= STALL_MS;
        let allow = failed || stalled;
        if !changed && allow == self.can_continue {
            return false;
        }
        self.can_continue = allow;
        let b = components::backend();
        if allow {
            (b.object_clear_flag)(self.action, chaos_ui::FLAG_HIDDEN);
        } else {
            (b.object_add_flag)(self.action, chaos_ui::FLAG_HIDDEN);
        }
        let mut line = [0; 40];
        let status = if complete {
            "初始化完成\0".as_bytes()
        } else if failed {
            "部分模块未能加载\0".as_bytes()
        } else if stalled {
            "加载时间较长\0".as_bytes()
        } else {
            loading_text(name, &mut line)
        };
        chaos_ui::label_set_text(&b, self.status, status);
        let percent = (u32::from(p.ready) * 100 / u32::from(p.total)) as u8;
        chaos_ui::label_set_text(&b, self.percent, &percent_text(percent));
        if !self.bar.is_null() {
            (ui::overlay_backend().progress_set)(self.bar, percent.into());
        }
        false
    }
}
