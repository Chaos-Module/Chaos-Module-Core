//! Local route of the Tools activity. Keep only handles for the currently
//! presented list. Retired trees cannot address an item in a newer layout.
use super::{components, platform, COUNT};
use crate::cards::{self, Edit, Item, Section, Source};
use chaos_ui::{DropTarget, EditCard, EditKind, EDIT_BUTTON_HEIGHT, EDIT_GAP};
use core::{ffi::c_void, ptr};

mod drag;

const LIMIT: usize = 2 * COUNT + crate::cube_readouts::LIMIT;
#[derive(Clone, Copy)]
struct Row {
    item: Item,
    section: Section,
    card: EditCard,
    y: i32,
}

static mut ACTIVE: bool = false;
static mut FAILED: bool = false;
static mut TOGGLE: *mut c_void = ptr::null_mut();
static mut CONTENT: *mut c_void = ptr::null_mut();
static mut ROWS: [Option<Row>; LIMIT] = [None; LIMIT];
static mut LEN: usize = 0;
static mut HIDDEN_TOP: i32 = 0;
static mut HOME_TOP: i32 = 0;
static mut TOOLS_TOP: i32 = 0;
static mut TARGET: Option<DropTarget> = None;

pub(super) unsafe fn active() -> bool {
    ACTIVE
}
pub(super) unsafe fn title() -> &'static [u8] {
    if FAILED {
        "保存失败\0".as_bytes()
    } else if ACTIVE {
        "编辑卡片\0".as_bytes()
    } else {
        "更多\0".as_bytes()
    }
}
pub(super) unsafe fn cancel() {
    drag::stop(false);
}
pub(super) unsafe fn dragging() -> bool {
    drag::held()
}
pub(super) unsafe fn unmount() {
    cancel();
    TOGGLE = ptr::null_mut();
    CONTENT = ptr::null_mut();
    TARGET = None;
    LEN = 0;
}
pub(super) unsafe fn reset() {
    unmount();
    ACTIVE = false;
    FAILED = false;
}
pub(super) unsafe fn finish() {
    cancel();
    ACTIVE = false;
    FAILED = false;
    super::DIRTY = true;
    super::schedule_repaint();
}
unsafe fn row(n: usize) -> Option<Row> {
    if n >= LEN {
        None
    } else {
        ROWS[n]
    }
}
unsafe fn editing() -> bool {
    ACTIVE
        && super::VISIBLE
        && !super::DIRTY
        && matches!(super::SELECTED, None)
        && !CONTENT.is_null()
}
unsafe fn apply(item: Item, edit: Edit) {
    if !editing() {
        return;
    }
    FAILED = !cards::change(item, edit);
    super::DIRTY = true;
    super::schedule_repaint();
}
unsafe extern "C" fn toggle(event: *mut c_void) {
    if super::DIRTY
        || matches!(super::SELECTED, Some(_))
        || TOGGLE.is_null()
        || platform::motion_event_object(event) != TOGGLE
        || !super::clicked(event)
    {
        return;
    }
    if ACTIVE {
        finish();
    } else {
        super::READING[super::PAGE_DEPTH + 1] = None;
        ACTIVE = true;
        FAILED = false;
        super::DIRTY = true;
        super::schedule_repaint();
    }
}
unsafe extern "C" fn corner(event: *mut c_void) {
    if !editing() || !super::clicked(event) || dragging() {
        return;
    }
    let object = platform::motion_event_object(event);
    if object.is_null() {
        return;
    }
    for n in 0..LEN {
        let Some(r) = row(n) else {
            continue;
        };
        let edit = match r.section {
            Section::More if object == r.card.left => Edit::Pin(true),
            Section::More if object == r.card.right => Edit::Hide(true),
            Section::Hidden if object == r.card.left => Edit::Hide(false),
            Section::Home if object == r.card.right => Edit::Pin(false),
            _ => continue,
        };
        apply(r.item, edit);
        return;
    }
}

unsafe fn section(b: &chaos_ui::Backend, section: Section, mut y: i32) -> i32 {
    let (title, empty) = match section {
        Section::More => ("更多\0", "暂无可见卡片\0"),
        Section::Hidden => ("已隐藏\0", ""),
        Section::Readouts => ("主页 · 状态监测\0", ""),
        Section::Home => ("主页 · 工具\0", "点左上角加号添加\0"),
    };
    if section == Section::Readouts {
        let mut present = false;
        cards::each(section, |_| present = true);
        if !present {
            return y;
        }
    }
    chaos_ui::section_heading(b, CONTENT, y, title.as_bytes());
    y += 50;
    if section == Section::Hidden {
        TARGET = Some(DropTarget::draw(b, CONTENT, y, "拖到这里隐藏\0".as_bytes()));
        y += DropTarget::HEIGHT + EDIT_GAP;
    }
    let start = y;
    cards::each(section, |item| {
        if LEN >= LIMIT {
            return;
        }
        let kind = match section {
            Section::More => EditKind::Tool {
                pinned: item.pinned,
            },
            Section::Hidden => EditKind::Hidden,
            Section::Home | Section::Readouts => EditKind::Home {
                removable: matches!(item.source, Source::Tool(_)),
            },
        };
        item.source.with_title(|title| {
            let Some(card) = EditCard::draw(b, CONTENT, y, title, kind, corner) else {
                return;
            };
            ROWS[LEN] = Some(Row {
                item,
                section,
                card,
                y,
            });
            LEN += 1;
            if section != Section::Hidden {
                drag::bind(card.object);
            }
            y += card.height + EDIT_GAP;
        });
    });
    if !empty.is_empty() && y == start {
        chaos_ui::section_heading(b, CONTENT, y, empty.as_bytes());
        y += 50;
    }
    y + 8
}

pub(super) unsafe fn render(b: &chaos_ui::Backend, content: *mut c_void, top: i32) {
    cards::sync();
    CONTENT = content;
    let mut y = top + 6;
    if ACTIVE {
        HIDDEN_TOP = section(b, Section::More, y);
        HOME_TOP = section(b, Section::Hidden, HIDDEN_TOP);
        TOOLS_TOP = section(b, Section::Readouts, HOME_TOP);
        y = section(b, Section::Home, TOOLS_TOP);
    } else {
        chaos_ui::section_heading(b, content, y, "工具\0".as_bytes());
        y += 50;
        let start = y;
        cards::each(Section::More, |item| {
            let Source::Tool(index) = item.source else {
                return;
            };
            item.source.with_title(|title| {
                let (_, height) = chaos_ui::wrapping_action_card(
                    b,
                    content,
                    y,
                    title,
                    Some(super::CLICK[index as usize]),
                );
                y += height + EDIT_GAP;
            });
        });
        y = super::extension::more(b, content, y);
        if y == start {
            let mut hidden = false;
            cards::each(Section::Hidden, |_| hidden = true);
            let msg = if hidden {
                "卡片已隐藏\0"
            } else {
                "暂无已启用功能\0"
            };
            chaos_ui::section_heading(b, content, y, msg.as_bytes());
            y += 50;
        }
        crate::core_pages::group_entry(b, content, y);
        y += 120;
    }
    TOGGLE = chaos_ui::edit_button(b, content, y + 6, ACTIVE, toggle).obj;
    chaos_ui::list_spacer(b, content, y + 6 + EDIT_BUTTON_HEIGHT, 26);
}
