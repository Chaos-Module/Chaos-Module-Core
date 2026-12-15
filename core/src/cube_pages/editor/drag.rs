//! Keep the pressed LVGL object alive. While captured, only a passive preview
//! follows the pointer. Reorder the saved layout once on a successful drop.
use super::{
    apply, components, editing, platform, row, Edit, Section, CONTENT, HIDDEN_TOP, HOME_TOP, LEN,
    TARGET, TOOLS_TOP,
};
use chaos_ui::{CardDrag, EditCard, EDIT_GAP, THEME};
use core::{ffi::c_void, ptr};

#[derive(Clone, Copy)]
struct Capture {
    from: usize,
    to: usize,
    hide: bool,
    finger: CardDrag,
    preview: *mut c_void,
    timer: *mut c_void,
}
static mut SESSION: Option<Capture> = None;

pub(super) unsafe fn held() -> bool {
    (*ptr::addr_of!(SESSION)).is_some_and(|c| c.finger.held)
}
pub(super) unsafe fn bind(object: *mut c_void) {
    platform::lvx_object_add_flag(object, crate::navigation::PRESS_LOCK);
    for code in [1, 2, 3, 8] {
        platform::lv_obj_add_event_cb(
            object,
            pointer as *const () as *const c_void,
            code,
            ptr::null_mut(),
        );
    }
}
unsafe extern "C" fn pointer(event: *mut c_void) {
    let object = platform::motion_event_object(event);
    if object.is_null() || !editing() {
        return;
    }
    let code = platform::lv_event_get_code(event);
    if code == 1 {
        let Some(from) = (0..LEN).find(|&n| row(n).is_some_and(|r| r.card.object == object)) else {
            return;
        };
        let Some(r) = row(from) else {
            return;
        };
        let (Some(at), Some(now)) = (
            platform::touch_point(event),
            platform::motion_milliseconds(),
        ) else {
            return;
        };
        stop(false);
        let timer = platform::lv_timer_create(tick, 30, ptr::null_mut());
        if timer.is_null() {
            return;
        }
        SESSION = Some(Capture {
            from,
            to: from,
            hide: false,
            finger: CardDrag::start(at, now, platform::list_scroll_y(CONTENT), r.y),
            timer,
            preview: ptr::null_mut(),
        });
        return;
    }
    let Some(c) = *ptr::addr_of!(SESSION) else {
        return;
    };
    if !row(c.from).is_some_and(|r| r.card.object == object) {
        return;
    }
    match code {
        2 => {
            if let Some(at) = platform::touch_point(event) {
                update(c, at, false);
            }
        }
        3 => stop(false),
        8 => stop(true),
        _ => {}
    }
}
unsafe extern "C" fn tick(timer: *mut c_void) {
    let Some(c) = *ptr::addr_of!(SESSION) else {
        return;
    };
    if timer != c.timer {
        return;
    }
    if !editing() {
        stop(false);
        return;
    }
    update(c, c.finger.position, true);
}

unsafe fn update(mut c: Capture, at: (i32, i32), scroll_tick: bool) {
    let Some(source) = row(c.from) else {
        stop(false);
        return;
    };
    let Some(now) = platform::motion_milliseconds() else {
        stop(false);
        return;
    };
    let mut scroll = platform::list_scroll_y(CONTENT);
    if !c.finger.update(at, now, scroll) {
        stop(false);
        return;
    }
    if !c.finger.held {
        SESSION = Some(c);
        return;
    }
    let b = components::backend();
    let y = c.finger.floating_y(source.card.height);
    if c.preview.is_null() {
        crate::motion::cancel_tap();
        source.item.source.with_title(|title| {
            c.preview = EditCard::floating(&b, super::super::SURFACE, y, title);
        });
        if c.preview.is_null() {
            stop(false);
            return;
        }
        source.card.placeholder(&b, true);
        platform::lv_obj_set_scroll_dir(CONTENT, 0);
    } else {
        platform::lvx_object_align(c.preview, platform::LV_ALIGN_TOP_LEFT, THEME.card_x, y);
    }
    let step = c.finger.scroll_step();
    if scroll_tick && step != 0 {
        let bottom = scroll
            .saturating_add(platform::list_scroll_bottom(CONTENT))
            .max(0);
        // At either end keep a legal destination under the finger. This also
        // lets someone hold a card at the bottom until "hide" reaches it,
        // without having to time the release before the Home section appears.
        let next = match (source.section, step > 0) {
            (Section::More, true) => {
                let drop_center = HIDDEN_TOP + 50 + chaos_ui::DropTarget::HEIGHT / 2;
                (scroll + step).min((drop_center - at.1).max(scroll))
            }
            (Section::Readouts, false) => {
                (scroll + step).max((HOME_TOP - THEME.header_h).min(scroll))
            }
            (Section::Readouts, true) => (scroll + step).min((TOOLS_TOP - 1 - at.1).max(scroll)),
            (Section::Home, false) => (scroll + step).max((TOOLS_TOP - THEME.header_h).min(scroll)),
            _ => scroll + step,
        }
        .clamp(0, bottom);
        if next != scroll {
            platform::list_scroll_to_y(CONTENT, next);
            scroll = platform::list_scroll_y(CONTENT);
        }
    }
    let finger_y = scroll + c.finger.position.1.max(THEME.header_h);
    let hide = source.section == Section::More && (HIDDEN_TOP..HOME_TOP).contains(&finger_y);
    if c.hide != hide {
        if let Some(target) = TARGET {
            target.highlight(&b, hide);
        }
        c.hide = hide;
    }
    let mut to = c.from;
    let in_section = match source.section {
        Section::More => finger_y < HIDDEN_TOP,
        Section::Readouts => (HOME_TOP..TOOLS_TOP).contains(&finger_y),
        Section::Home => finger_y >= TOOLS_TOP,
        Section::Hidden => false,
    };
    if in_section {
        for n in 0..LEN {
            let Some(r) = row(n) else {
                continue;
            };
            if r.section != source.section {
                continue;
            }
            let middle = r.y + r.card.height / 2;
            if n < c.from && finger_y <= middle {
                to = n;
                break;
            }
            if n > c.from && finger_y >= middle {
                to = n;
            }
        }
    }
    if to != c.to {
        c.to = to;
        arrange(c.from, c.to);
    }
    SESSION = Some(c);
}

/// Use the original row coordinates, including multi-line heights. Reversing a
/// move never accumulates rounding errors, and the content height is invariant.
unsafe fn arrange(from: usize, to: usize) {
    let (Some(source), Some(destination)) = (row(from), row(to)) else {
        return;
    };
    let b = components::backend();
    let stride = source.card.height + EDIT_GAP;
    for n in 0..LEN {
        let Some(r) = row(n) else {
            continue;
        };
        if r.section != source.section {
            continue;
        }
        let y = if n == from {
            if to > from {
                destination.y + destination.card.height - source.card.height
            } else {
                destination.y
            }
        } else if from < n && n <= to {
            r.y - stride
        } else if to <= n && n < from {
            r.y + stride
        } else {
            r.y
        };
        r.card.place(&b, y);
    }
}

pub(super) unsafe fn stop(drop: bool) {
    let Some(c) = ptr::replace(ptr::addr_of_mut!(SESSION), None) else {
        return;
    };
    platform::lv_timer_del(c.timer);
    if c.preview.is_null() {
        return;
    }
    let b = components::backend();
    platform::lvx_object_delete(c.preview);
    platform::lv_obj_set_scroll_dir(CONTENT, platform::LV_DIR_VER);
    if c.hide {
        if let Some(target) = TARGET {
            target.highlight(&b, false);
        }
    }
    let Some(source) = row(c.from) else {
        return;
    };
    source.card.placeholder(&b, false);
    if c.to != c.from {
        arrange(c.from, c.from);
    }
    if !drop {
        return;
    }
    if c.hide {
        apply(source.item, Edit::Hide(true));
    } else if c.from != c.to {
        if let Some(dest) = row(c.to) {
            apply(
                source.item,
                Edit::Move {
                    to: dest.item.slot as usize,
                    home: matches!(source.section, Section::Home | Section::Readouts),
                },
            );
        }
    }
}
