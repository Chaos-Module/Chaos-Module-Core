// SPDX-License-Identifier: Apache-2.0
//! The shell knows the delivery status. Installed pages are owned by the Cube.
use super::*;
use crate::cube_intake::{self, ModuleState};
const TITLE: &[u8] = "功能扩展包\0".as_bytes();

pub(crate) fn slot() -> Option<usize> {
    cube_intake::extension_slot()
}

const EMPTY: [(*mut c_void, u32); 16] = [(ptr::null_mut(), 0); 16];
static mut LINKS: [(*mut c_void, u32); 16] = EMPTY;
static mut HOME_STATE: Option<(ModuleState, u32)> = None;

pub(crate) unsafe fn home_changed() -> bool {
    slot().is_some() && HOME_STATE != Some((status(), cube_intake::update_revision()))
}

pub(crate) unsafe fn home(parent: *mut c_void, y: i32) -> i32 {
    LINKS = EMPTY;
    let Some(index) = slot() else { return y };
    let state = status();
    HOME_STATE = Some((state, cube_intake::update_revision()));
    let b = components::backend();
    if state == ModuleState::Disabled {
        chaos_ui::section_heading(&b, parent, y + 15, "扩展\0".as_bytes());
        chaos_ui::action_card(&b, parent, y + 65, TITLE, Some(open));
        return y + 171;
    }
    let Some((pages, _)) = active_pages(index) else {
        return y;
    };
    let mut bottom = y;
    for (n, id) in cube_intake::extension_pages().into_iter().enumerate() {
        let page = u32::from(id);
        if page == 0 || page >= pages.count {
            continue;
        }
        let Some(title) = text((pages.title)(page), 128) else {
            continue;
        };
        if bottom == y {
            chaos_ui::section_heading(&b, parent, y + 15, "扩展\0".as_bytes());
            bottom += 65;
        } else {
            bottom += chaos_ui::EDIT_GAP;
        }
        let (object, h) = chaos_ui::wrapping_action_card(&b, parent, bottom, title, Some(shortcut));
        LINKS[n] = (object, page);
        bottom += h;
    }
    bottom
}

unsafe extern "C" fn shortcut(event: *mut c_void) {
    if !crate::core_pages::clicked(event) || !cube_runtime::is_ui_owner() || home_changed() {
        return;
    }
    let object = platform::motion_event_object(event);
    if object.is_null() {
        return;
    }
    let Some(&(_, page)) = (&*ptr::addr_of!(LINKS))
        .iter()
        .find(|&&(link, _)| link == object)
    else {
        return;
    };
    let Some(index) = slot() else { return };
    if active_pages(index).is_some_and(|(pages, _)| page < pages.count) {
        ENTRY_PAGE = Some((index, page));
        open_module(index);
    }
}

pub(super) unsafe fn more(b: &chaos_ui::Backend, parent: *mut c_void, y: i32) -> i32 {
    if slot().is_none() {
        return y;
    }
    chaos_ui::action_card(b, parent, y, TITLE, Some(manage));
    y + 106 + chaos_ui::EDIT_GAP
}

unsafe extern "C" fn manage(event: *mut c_void) {
    if !clicked(event) || DIRTY || matches!(SELECTED, Some(_)) || editor::active() {
        return;
    }
    if let Some(index) = slot() {
        READING[0] = None;
        SELECTED = Some(index);
        STACK[0] = 0;
        DEPTH = 0;
        DIRTY = true;
        schedule_repaint();
    }
}
pub(crate) unsafe fn settings(parent: *mut c_void, y: i32) -> i32 {
    if slot().is_none() {
        return y;
    }
    chaos_ui::navigation_card(
        &components::backend(),
        parent,
        chaos_ui::InfoCardSpec {
            y,
            title: TITLE,
            value: "管理扩展包功能\0".as_bytes(),
        },
        open,
    );
    y + 120
}
unsafe extern "C" fn open(event: *mut c_void) {
    if !crate::core_pages::clicked(event) || !cube_runtime::is_ui_owner() {
        return;
    }
    if let Some(i) = slot() {
        if crate::navigation::open_module(i) {
            return;
        }
        prepare_opening(i);
        crate::core_pages::open(crate::core_pages::TOOLS_ID);
    }
}
pub(super) unsafe fn selected() -> bool {
    matches!(SELECTED, Some(i) if Some(i) == slot())
}
pub(super) fn title() -> &'static [u8] {
    TITLE
}
static mut LAST: Option<ModuleState> = None;
fn status() -> ModuleState {
    slot()
        .and_then(cube_intake::watch_module)
        .map_or(ModuleState::Unavailable, |(_, s)| s)
}
pub(super) unsafe fn refresh() {
    if VISIBLE && selected() && SELECTED.and_then(active_pages).is_none() && LAST != Some(status())
    {
        DIRTY = true;
        schedule_repaint();
    }
}
unsafe extern "C" fn enable(event: *mut c_void) {
    if clicked(event) && selected() && !DIRTY {
        if let Some(i) = slot() {
            if cube_intake::request_watch_start(i) {
                DIRTY = true;
                schedule_repaint();
            }
        }
    }
}
pub(super) unsafe fn fallback(b: &chaos_ui::Backend, content: *mut c_void, y: i32) {
    let state = status();
    LAST = Some(state);
    let (label, tint) = match state {
        ModuleState::Disabled => ("未安装\0", chaos_ui::ButtonKind::Danger),
        ModuleState::Installed => ("已安装，未启用\0", chaos_ui::ButtonKind::Secondary),
        ModuleState::RestartRequired => ("重启后生效\0", chaos_ui::ButtonKind::Secondary),
        ModuleState::Unavailable => ("服务不可用\0", chaos_ui::ButtonKind::Danger),
        _ => ("正在处理\0", chaos_ui::ButtonKind::Secondary),
    };
    chaos_ui::tinted_info_card(
        b,
        content,
        chaos_ui::InfoCardSpec {
            y,
            title: "安装状态\0".as_bytes(),
            value: label.as_bytes(),
        },
        tint,
        None,
    );
    if state == ModuleState::Disabled {
        unsafe extern "C" fn purchase(event: *mut c_void) {
            if clicked(event) && selected() && !DIRTY && status() == ModuleState::Disabled {
                crate::navigation::open(crate::core_pages::PURCHASE_ID);
            }
        }
        chaos_ui::navigation_card(
            b,
            content,
            chaos_ui::InfoCardSpec {
                y: y + 120,
                title: "购买扩展包\0".as_bytes(),
                value: "支持Chaos开发\0".as_bytes(),
            },
            purchase,
        );
    } else if state == ModuleState::Installed {
        chaos_ui::action_card(b, content, y + 120, "启用扩展包\0".as_bytes(), Some(enable));
    }
}
