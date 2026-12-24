// SPDX-License-Identifier: Apache-2.0
//! The first launch uses the home canvas itself. There is no home page
//! underneath the notice to uncover by swiping back.
use crate::{components, core_pages, platform, ui};
use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicU8, Ordering::*},
};

pub(crate) const TEXT: &str = include_str!("agreement.txt");
pub(crate) const TITLE: &[u8] = "用户协议\0".as_bytes();
const REQUIRED: u8 = 0;
const SAVING: u8 = 1;
const FAILED: u8 = 2;
const ACCEPTED: u8 = 3;
const REVOKING: u8 = 4;
const REVOKE_FAILED: u8 = 5;
const STOPPING: u8 = 6;
static STATUS: AtomicU8 = AtomicU8::new(REQUIRED);

pub(crate) fn required() -> bool {
    STATUS.load(Acquire) == REQUIRED
}

pub(crate) fn accepted() -> bool {
    matches!(STATUS.load(Acquire), ACCEPTED | REVOKE_FAILED)
}

// The worker owns saving. Never report consent until the complete
// record for this exact revision has been published.
pub(crate) fn restore(valid: bool) {
    if valid {
        STATUS.store(ACCEPTED, Release);
    }
}
pub(crate) fn pending() -> bool {
    matches!(STATUS.load(Acquire), SAVING | REVOKING | STOPPING)
}

pub(crate) fn stopping() -> bool {
    STATUS.load(Acquire) == STOPPING
}

// The record is already gone, even if power is lost during teardown.
// Do not allow a new acceptance to race the previous session's callbacks.
pub(crate) fn stopped() {
    let _ = STATUS.compare_exchange(STOPPING, REQUIRED, AcqRel, Acquire);
}

pub(crate) fn flush(save: impl FnOnce() -> bool, revoke: impl FnOnce() -> bool) {
    let next = match STATUS.load(Acquire) {
        SAVING => {
            if save() {
                ACCEPTED
            } else {
                FAILED
            }
        }
        REVOKING => {
            if revoke() {
                STOPPING
            } else {
                REVOKE_FAILED
            }
        }
        _ => return,
    };
    STATUS.store(next, Release);
}

type Obj = *mut c_void;
#[derive(Default)]
struct Gate {
    list: Obj,
    action: Obj,
    label: Obj,
    reached_end: bool,
    shown: Option<u8>,
}
static mut GATE: Option<Gate> = None;

struct Review {
    action: chaos_ui::InfoCard,
    back: chaos_ui::InfoCard,
    confirming: bool,
    shown: Option<(u8, bool)>,
}
static mut REVIEW: Option<Review> = None;

pub(crate) unsafe fn reset() {
    REVIEW = None;
    GATE = None;
}

pub(crate) unsafe fn cancel_confirmation() {
    if let Some(page) = (&mut *ptr::addr_of_mut!(REVIEW)).as_mut() {
        page.confirming = false;
    }
}

pub(crate) unsafe fn refresh_review() {
    let Some(page) = (&mut *ptr::addr_of_mut!(REVIEW)).as_mut() else {
        return;
    };
    let status = STATUS.load(Acquire);
    let key = (status, page.confirming);
    if page.shown == Some(key) {
        return;
    }
    page.shown = Some(key);
    let b = components::backend();
    let (first, second) = match key {
        (STOPPING, _) => ("正在停用模块…\0", "请稍候\0"),
        (REVOKING | REQUIRED, _) => ("正在撤回…\0", "请稍候\0"),
        (_, true) => ("取消撤回\0", "确认撤回并退出\0"),
        (REVOKE_FAILED, _) => ("撤回失败，重试\0", "返回\0"),
        _ => ("撤回同意\0", "返回\0"),
    };
    chaos_ui::label_set_text(&b, page.action.title, first.as_bytes());
    chaos_ui::label_set_text(&b, page.back.title, second.as_bytes());
    (b.object_set_bg)(
        page.back.surface,
        if page.confirming {
            chaos_ui::THEME.danger
        } else {
            chaos_ui::THEME.surface
        },
    );
}

unsafe extern "C" fn review_click(event: Obj) {
    if !core_pages::clicked(event) || !accepted() {
        return;
    }
    let Some(page) = (&mut *ptr::addr_of_mut!(REVIEW)).as_mut() else {
        return;
    };
    let target = platform::motion_event_object(event);
    if target == page.action.surface {
        // A double tap on the first button cannot confirm withdrawal.
        page.confirming = !page.confirming;
    } else if target == page.back.surface {
        if !page.confirming {
            core_pages::back();
            return;
        }
        page.confirming = false;
        STATUS.store(REVOKING, Release);
        crate::cube_intake::agreement_changed();
    }
    refresh_review();
}

unsafe extern "C" fn agree(event: Obj) {
    if !core_pages::clicked(event) {
        return;
    }
    let Some(g) = (&*ptr::addr_of!(GATE)).as_ref() else {
        return;
    };
    if g.action != platform::motion_event_object(event) || !g.reached_end {
        return;
    }
    let previous = STATUS.load(Acquire);
    if matches!(previous, REQUIRED | FAILED)
        && STATUS
            .compare_exchange(previous, SAVING, AcqRel, Acquire)
            .is_ok()
    {
        crate::cube_intake::agreement_changed();
        refresh();
    }
}

unsafe extern "C" fn scroll(event: Obj) {
    let Some(g) = (&mut *ptr::addr_of_mut!(GATE)).as_mut() else {
        return;
    };
    if g.list != platform::motion_event_object(event) || g.reached_end {
        return;
    }
    if platform::list_scroll_y(g.list) > 0 && platform::list_scroll_bottom(g.list) <= 1 {
        g.reached_end = true;
        refresh();
    }
}

pub(crate) unsafe fn refresh() {
    let Some(g) = (&mut *ptr::addr_of_mut!(GATE)).as_mut() else {
        return;
    };
    let status = STATUS.load(Acquire);
    if !g.reached_end || g.shown == Some(status) {
        return;
    }
    g.shown = Some(status);
    let b = components::backend();
    let (title, color) = match status {
        REQUIRED => ("已阅读并同意\0", chaos_ui::THEME.accent),
        FAILED => ("保存失败，重试\0", chaos_ui::THEME.danger),
        _ => ("正在保存…\0", chaos_ui::THEME.surface_alt),
    };
    chaos_ui::label_set_text(&b, g.label, title.as_bytes());
    (b.object_set_bg)(g.action, color);
    if matches!(status, REQUIRED | FAILED) {
        (b.object_add_flag)(g.action, platform::LV_OBJ_FLAG_CLICKABLE);
    } else {
        (b.object_clear_flag)(g.action, platform::LV_OBJ_FLAG_CLICKABLE);
    }
}

// Each line in the supplied file is a heading or its full paragraph.
// Insert explicit UTF-8 line breaks because native label wrapping varies.
fn wrap(text: &str, columns: usize, out: &mut [u8]) -> Option<i32> {
    let (mut offset, mut col, mut rows) = (0, 0, 1);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let avoid_orphan = col + 1 == columns
            && chars
                .peek()
                .is_some_and(|p| matches!(*p, '，' | '。' | '；' | '：' | '、' | '）' | '”'));
        if col == columns || avoid_orphan {
            *out.get_mut(offset)? = b'\n';
            offset += 1;
            rows += 1;
            col = 0;
        }
        let end = offset + c.len_utf8();
        c.encode_utf8(out.get_mut(offset..end)?);
        offset = end;
        col += 1;
    }
    *out.get_mut(offset)? = 0;
    Some(rows)
}

pub(crate) unsafe fn render(list: Obj, first: bool) {
    if list.is_null() {
        return;
    }
    let b = components::backend();
    let mut y = ui::HEADER_H + 8;
    let mut buf = [0u8; 512];
    for (i, text) in TEXT.lines().enumerate() {
        let heading = i % 2 == 0;
        let size = if heading { 28 } else { 24 };
        let Some(lines) = wrap(text, ((ui::SCREEN_W - 48) / size) as usize, &mut buf) else {
            return;
        };
        if chaos_ui::label(
            &b,
            list,
            chaos_ui::LabelSpec {
                text: &buf,
                x: 24,
                y,
                size,
                color: if heading {
                    chaos_ui::THEME.text
                } else {
                    0xcccccc
                },
                ..Default::default()
            },
        )
        .is_null()
        {
            return;
        }
        y += if heading { 44 } else { lines * 36 + 24 };
    }
    if first {
        let reject = chaos_ui::action_card_with_height(
            &b,
            list,
            y,
            78,
            "不同意并退出\0".as_bytes(),
            Some(ui::back_clicked),
        );
        if reject.is_null() {
            return;
        }
        let accept = chaos_ui::action_card_parts(
            &b,
            list,
            y + 90,
            78,
            "请滑至底部\0".as_bytes(),
            Some(agree),
        );
        if accept.surface.is_null() || accept.title.is_null() {
            return;
        }
        (b.object_clear_flag)(accept.surface, platform::LV_OBJ_FLAG_CLICKABLE);
        GATE = Some(Gate {
            list,
            action: accept.surface,
            label: accept.title,
            ..Default::default()
        });
        platform::lv_obj_add_event_cb(
            list,
            scroll as *const () as _,
            platform::LIST_INDICATOR_EVENTS.0,
            ptr::null_mut(),
        );
    } else {
        let note = "撤回后将停用所有模块\n并退出 Chaos。重新同意\n后恢复原有启用状态。\0";
        if chaos_ui::label(
            &b,
            list,
            chaos_ui::LabelSpec {
                text: note.as_bytes(),
                x: 24,
                y,
                size: 24,
                color: chaos_ui::THEME.text_dim,
                ..Default::default()
            },
        )
        .is_null()
        {
            return;
        }
        y += 124;
        let action = chaos_ui::action_card_parts(
            &b,
            list,
            y,
            78,
            "撤回同意\0".as_bytes(),
            Some(review_click),
        );
        let back = chaos_ui::action_card_parts(
            &b,
            list,
            y + 90,
            78,
            "返回\0".as_bytes(),
            Some(review_click),
        );
        if action.title.is_null() || back.title.is_null() {
            return;
        }
        REVIEW = Some(Review {
            action,
            back,
            confirming: false,
            shown: None,
        });
        refresh_review();
    }
    chaos_ui::list_spacer(&b, list, y + 168, 30);
}
