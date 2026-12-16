// SPDX-License-Identifier: Apache-2.0
//! The shell knows the delivery status. Installed pages are owned by the Cube.
use super::*;
use crate::cube_intake::{self, ModuleState};
const TITLE: &[u8] = "功能扩展包\0".as_bytes();

pub(crate) fn slot() -> Option<usize> {
    cube_intake::extension_slot()
}

pub(crate) unsafe fn home(parent: *mut c_void, y: i32) -> i32 {
    if slot().is_none() {
        return y;
    }
    let b = components::backend();
    chaos_ui::section_heading(&b, parent, y + 15, "扩展\0".as_bytes());
    chaos_ui::action_card(&b, parent, y + 65, TITLE, Some(open));
    y + 171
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
        // Purchase channel intentionally left unbound.
        chaos_ui::info_card(
            b,
            content,
            chaos_ui::InfoCardSpec {
                y: y + 120,
                title: "购买扩展包\0".as_bytes(),
                value: "支持Chaos开发\0".as_bytes(),
            },
        );
    } else if state == ModuleState::Installed {
        chaos_ui::action_card(b, content, y + 120, "启用扩展包\0".as_bytes(), Some(enable));
    }
}
