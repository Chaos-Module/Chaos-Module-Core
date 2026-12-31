//! Native ChaosConnect pages. The UI owns controls and submits session choices.

#[cfg(not(chaos_lvgl8))]
use crate::connect::p67::{self, Discovery, Permission, Status};
#[cfg(chaos_lvgl8)]
use crate::connect::n67::{self as p67, Discovery, Permission, Status};
use crate::{
    app::FirmwarePageDescriptor,
    components,
    core_pages, platform, ui,
};
use chaos_ui::InfoCardSpec;
use core::{ffi::c_void, ptr};

#[cfg(chaos_connect_plugin)]
mod plugin;

pub(crate) const CONNECT_ID: u16 = 5;
pub(crate) const APPROVAL_ID: u16 = 6;
const UPDATE_MS: u32 = 250;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Approval {
    Missing,
    Waiting,
    Submitted,
    Resolved(Permission),
    Granted(u8),
    Closed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Connect {
        enabled: bool,
        status: &'static [u8],
        waiting: bool,
    },
    Approval(Approval, u8),
}

struct Page {
    #[cfg(chaos_connect_plugin)]
    plugin: bool,
    #[cfg(chaos_connect_plugin)]
    editor: plugin::Editor,
    root: *mut c_void,
    body_root: *mut c_void,
    body: *mut c_void,
    clock: *mut c_void,
    timer: *mut c_void,
    visible: bool,
    supported: bool,
    failed: bool,
    epoch: Option<u32>,
    submitted: bool,
    selected: u8,
    view: Option<View>,
}

impl Page {
    const fn new() -> Self {
        Self {
            #[cfg(chaos_connect_plugin)]
            plugin: false,
            #[cfg(chaos_connect_plugin)]
            editor: plugin::Editor::new(),
            root: ptr::null_mut(),
            body_root: ptr::null_mut(),
            body: ptr::null_mut(),
            clock: ptr::null_mut(),
            timer: ptr::null_mut(),
            visible: false,
            supported: false,
            failed: false,
            epoch: None,
            submitted: false,
            selected: 0,
            view: None,
        }
    }

    unsafe fn pause(&mut self) {
        #[cfg(chaos_target_generated)]
        crate::motion::settle();
        self.visible = false;
        if !self.timer.is_null() {
            platform::lv_timer_del(self.timer);
            self.timer = ptr::null_mut();
        }
    }
}

// All access, including timer and action callbacks, runs on the LVGL owner.
static mut CONNECT: Page = Page::new();
static mut APPROVAL: Page = Page::new();

unsafe fn page_state(page: *mut c_void) -> Option<(bool, *mut Page)> {
    let page = page.cast::<FirmwarePageDescriptor>().as_ref()?;
    match page.page_id {
        CONNECT_ID => Some((false, ptr::addr_of_mut!(CONNECT))),
        APPROVAL_ID => Some((true, ptr::addr_of_mut!(APPROVAL))),
        _ => None,
    }
}

pub(crate) unsafe extern "C" fn open(event: *mut c_void) {
    if core_pages::clicked(event) {
        core_pages::open(CONNECT_ID);
    }
}

pub extern "C" fn on_create(page: *mut c_void, root: *mut c_void, _: *mut c_void) -> i32 {
    unsafe {
        if let Some((approval, page)) = page_state(page) {
            let page = &mut *page;
            page.pause();
            *page = Page::new();
            page.root = root;
            page.supported = p67::supported();
            #[cfg(chaos_connect_plugin)]
            if approval && plugin::take() {
                page.plugin = true;
                page.failed = !plugin::start();
            }
            if approval {
                page.epoch = p67::pending().or_else(p67::authorized_epoch);
                page.selected = crate::connect::grants::CUBES | crate::connect::grants::CAPTURES;
            }
            if !root.is_null() {
                let title = if approval {
                    "App 权限\0"
                } else {
                    "Connect\0"
                };
                #[cfg(chaos_connect_plugin)]
                let title = if page.plugin { "插件权限\0" } else { title };
                page.body_root = chaos_ui::page_surface(&components::backend(), root);
                let header = components::titled_header(root, title.as_bytes(), ui::back_clicked);
                page.clock = header.clock;
            }
        }
    }
    0
}

pub extern "C" fn on_resume(page: *mut c_void) -> i32 {
    unsafe {
        if let Some((approval, page)) = page_state(page) {
            let state = &mut *page;
            if !state.root.is_null() {
                state.visible = true;
                if state.timer.is_null() {
                    let tick = if approval {
                        approval_tick
                    } else {
                        connect_tick
                    };
                    state.timer = platform::lv_timer_create(tick, UPDATE_MS, ptr::null_mut());
                }
                refresh(state, approval);
            }
        }
    }
    0
}

pub extern "C" fn on_pause(page: *mut c_void) -> i32 {
    unsafe {
        if let Some((_, state)) = page_state(page) {
            (*state).pause();
        }
    }
    0
}

pub extern "C" fn on_destroy(page: *mut c_void) -> i32 {
    unsafe {
        if let Some((_, state)) = page_state(page) {
            #[cfg(chaos_target_generated)]
            crate::motion::forget_tree((*state).root);
            (*state).pause();
            state.write(Page::new());
        }
    }
    0
}

unsafe extern "C" fn connect_tick(timer: *mut c_void) {
    let state = &mut *ptr::addr_of_mut!(CONNECT);
    if state.visible && state.timer == timer {
        #[cfg(all(chaos_target_generated, not(chaos_lvgl8)))]
        if crate::navigation::transitioning() || crate::navigation::pending() {
            return;
        }
        // One prompt per transport epoch. Swiping back dismisses the prompt
        // without approving it. The user can reopen it from this page.
        if let Some(epoch) = p67::pending() {
            if state.epoch != Some(epoch) {
                state.epoch = Some(epoch);
                #[cfg(chaos_connect_plugin)]
                plugin::android();
                core_pages::open(APPROVAL_ID);
                return;
            }
        }
        refresh(state, false);
    }
}

unsafe extern "C" fn approval_tick(timer: *mut c_void) {
    let state = &mut *ptr::addr_of_mut!(APPROVAL);
    if state.visible && state.timer == timer {
        #[cfg(chaos_connect_plugin)]
        if state.plugin { refresh(state, true); return; }
        // A replacement phone must never inherit the actions already on screen.
        // A blank permissions page may pick up its first request only.
        if state.epoch.is_none() {
            state.epoch = p67::pending();
            state.selected = crate::connect::grants::CUBES | crate::connect::grants::CAPTURES;
        } else if p67::pending() != state.epoch && !state.submitted {
            state.epoch = p67::pending().or_else(p67::authorized_epoch);
            state.selected = crate::connect::grants::CUBES | crate::connect::grants::CAPTURES;
        }
        refresh(state, true);
    }
}

unsafe fn refresh(page: &mut Page, approval: bool) {
    if !page.clock.is_null() {
        let mut clock = *b"--:--\0";
        ui::format_clock(&mut clock);
        platform::lvx_label_set_text(page.clock, clock.as_ptr());
    }
    #[cfg(chaos_connect_plugin)]
    if page.plugin { plugin::refresh(page); return; }
    let view = if approval {
        View::Approval(match page.epoch {
            None => Approval::Missing,
            Some(epoch) => match p67::resolved(epoch) {
                Some(choice) => Approval::Resolved(choice),
                None if p67::granted_mask(epoch).is_some() => {
                    Approval::Granted(p67::granted_mask(epoch).unwrap_or(0))
                }
                None if p67::pending() != Some(epoch) => Approval::Closed,
                None if page.submitted => Approval::Submitted,
                None => Approval::Waiting,
            }}, page.selected)
    } else {
        let enabled = p67::enabled();
        let waiting = p67::pending().is_some();
        let discovery = p67::discovery();
        #[cfg(chaos_connect_plugin)]
        let plugin_online = crate::connect::plugin::online();
        #[cfg(not(chaos_connect_plugin))]
        let plugin_online = false;
        let status = if !page.supported {
            "固件不支持\0"
        } else if page.failed {
            "启动失败\0"
        } else if waiting {
            "等待确认\0"
        } else if plugin_online {
            "已连接\0"
        } else {
            match p67::status() {
                Status::Off if enabled => "正在开启\0",
                Status::Off => "未连接\0",
                Status::Starting if !enabled => "正在关闭\0",
                Status::Starting => "正在开启\0",
                Status::Listening if !enabled => "正在关闭\0",
                Status::Listening => match discovery {
                    Discovery::Off => "等待手机连接\0",
                    Discovery::Requested => "正在开启发现\0",
                    Discovery::Visible => "可被手机发现\0",
                    Discovery::Failed => "请检查蓝牙\0",
                },
                Status::Authorizing if !enabled => "正在关闭\0",
                Status::Authorizing => "连接未授权\0",
                Status::Connected if !enabled => "正在关闭\0",
                Status::Connected => "已连接\0",
                Status::Stopping => "正在关闭\0",
                Status::RecoveryRequired => "需重启恢复\0",
            }
        };
        View::Connect {
            enabled,
            status: status.as_bytes(),
            waiting,
        }
    };
    if page.view == Some(view) {
        return;
    }
    if !page.body.is_null() {
        platform::lvx_object_delete(page.body);
    }
    if page.body_root.is_null() {
        return;
    }
    page.body = core_pages::scrolling_body(page.body_root);
    if page.body.is_null() {
        page.view = None;
        return;
    }
    let b = components::backend();
    let top = ui::HEADER_H;
    match view {
        View::Connect {
            enabled,
            status,
            waiting,
        } => {
            let toggle = (page.supported && p67::status() != Status::RecoveryRequired)
                .then_some(toggle_connection as unsafe extern "C" fn(*mut c_void));
            chaos_ui::compact_toggle_card(
                &b,
                page.body,
                top + 13,
                "启用\0".as_bytes(),
                enabled,
                toggle,
            );
            chaos_ui::section_heading(&b, page.body, top + 100, "状态显示\0".as_bytes());
            chaos_ui::info_card(
                &b,
                page.body,
                InfoCardSpec {
                    y: top + 149,
                    title: "连接状态\0".as_bytes(),
                    value: status,
                },
            );
            #[cfg(chaos_application_service)]
            if enabled && !waiting && p67::status() == Status::Listening {
                let label = match p67::discovery() {
                    Discovery::Requested | Discovery::Visible => "停止发现\0",
                    _ => "允许发现 60 秒\0",
                };
                chaos_ui::section_heading(&b, page.body, top + 273, "蓝牙配对\0".as_bytes());
                chaos_ui::action_card_with_height(
                    &b,
                    page.body,
                    top + 322,
                    70,
                    label.as_bytes(),
                    Some(toggle_discovery),
                );
                chaos_ui::action_card_with_height(&b, page.body, top + 404, 70,
                    "插件权限\0".as_bytes(), Some(plugin::open));
                page.view = Some(view);
                return;
            }
            chaos_ui::section_heading(&b, page.body, top + 273, "权限控制\0".as_bytes());
            let title = if waiting {
                "确认连接\0"
            } else {
                "App 权限\0"
            };
            chaos_ui::action_card_with_height(
                &b,
                page.body,
                top + 322,
                70,
                title.as_bytes(),
                Some(open_approval),
            );
            #[cfg(chaos_connect_plugin)]
            chaos_ui::action_card_with_height(&b, page.body, top + 404, 70,
                "插件权限\0".as_bytes(), Some(plugin::open));
        }
        View::Approval(approval, selected) => {
            let value = match approval {
                Approval::Missing => "暂无连接请求\0",
                Approval::Waiting => "仅本次连接\0",
                Approval::Submitted => "正在确认\0",
                Approval::Resolved(Permission::Deny) => "已拒绝连接\0",
                Approval::Resolved(Permission::Read) => "已允许查看\0",
                Approval::Resolved(Permission::Transfer) => "已允许投递\0",
                #[cfg(chaos_application_service)]
                Approval::Resolved(Permission::Media) => "可下载截录屏\0",
                Approval::Granted(_) => "已按选择授权\0",
                Approval::Closed => "连接请求已结束\0",
            };
            chaos_ui::info_card(
                &b,
                page.body,
                InfoCardSpec {
                    y: top + 1,
                    title: "连接请求\0".as_bytes(),
                    value: value.as_bytes(),
                },
            );
            if approval == Approval::Waiting {
                chaos_ui::section_heading(&b, page.body, top + 92, "快速授权\0".as_bytes());
                chaos_ui::action_card_with_height(
                    &b,
                    page.body,
                    top + 137,
                    70,
                    "完整访问\0".as_bytes(),
                    Some(allow_full),
                );
                chaos_ui::section_heading(&b, page.body, top + 225, "按需选择\0".as_bytes());
                let choices: &[(u8, &str, unsafe extern "C" fn(*mut c_void))] = &[
                    (crate::connect::grants::CUBES, "模块管理\0", toggle_cubes),
                    (crate::connect::grants::BROWSE, "文件浏览\0", toggle_browse),
                    (crate::connect::grants::UPLOAD, "文件上传\0", toggle_upload),
                    (crate::connect::grants::CHANGE, "文件修改\0", toggle_change),
                    (crate::connect::grants::THEMES, "系统美化包\0", toggle_themes),
                    (crate::connect::grants::TERMINAL, "远程终端\0", toggle_terminal),
                    #[cfg(chaos_application_service)]
                    (crate::connect::grants::CAPTURES, "截屏与录屏\0", toggle_captures),
                ];
                for (index, (bit, title, action)) in choices.iter().enumerate() {
                    let y = top + 270 + index as i32 * 78;
                    chaos_ui::compact_toggle_card(
                        &b,
                        page.body,
                        y,
                        title.as_bytes(),
                        selected & *bit != 0,
                        Some(*action),
                    );
                }
                chaos_ui::action_card_with_height(
                    &b,
                    page.body,
                    top + 270 + choices.len() as i32 * 78 + 12,
                    70,
                    "确认所选权限\0".as_bytes(),
                    Some(submit_selected),
                );
                chaos_ui::action_card_with_height(
                    &b,
                    page.body,
                    top + 270 + choices.len() as i32 * 78 + 90,
                    70,
                    "拒绝连接\0".as_bytes(),
                    Some(deny),
                );
            }
        }
    }
    page.view = Some(view);
}

unsafe extern "C" fn toggle_connection(event: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(CONNECT);
    if page.visible && core_pages::clicked(event) {
        let enable = !p67::enabled();
        #[cfg(chaos_connect_plugin)]
        if enable && !plugin::start() {
            page.failed = true;
            return;
        }
        page.failed = !p67::set_enabled(enable);
    }
}

#[cfg(chaos_application_service)]
unsafe extern "C" fn toggle_discovery(event: *mut c_void) {
    if core_pages::clicked(event) && (*ptr::addr_of!(CONNECT)).visible {
        p67::toggle_discovery();
    }
}

unsafe extern "C" fn open_approval(event: *mut c_void) {
    if core_pages::clicked(event) && (*ptr::addr_of!(CONNECT)).visible {
        #[cfg(chaos_connect_plugin)]
        plugin::android();
        (*ptr::addr_of_mut!(CONNECT)).epoch = p67::pending();
        (*ptr::addr_of_mut!(APPROVAL)).selected =
            crate::connect::grants::CUBES | crate::connect::grants::CAPTURES;
        core_pages::open(APPROVAL_ID);
    }
}

unsafe fn apply_choice(event: *mut c_void, choice: Permission) {
    let page = &mut *ptr::addr_of_mut!(APPROVAL);
    if page.visible && !page.submitted && core_pages::clicked(event) {
        if let Some(epoch) = page.epoch {
            page.submitted = p67::decide(epoch, choice);
        }
    }
}

unsafe fn apply_grants(event: *mut c_void, selected: u8) {
    let page = &mut *ptr::addr_of_mut!(APPROVAL);
    if page.visible && !page.submitted && core_pages::clicked(event) {
        if let Some(epoch) = page.epoch {
            page.submitted = p67::decide_grants(epoch, selected);
            if page.submitted {
                page.selected = selected;
            }
        }
    }
}

unsafe extern "C" fn allow_full(event: *mut c_void) {
    apply_grants(event, crate::connect::grants::ENABLED);
}

unsafe fn toggle_grant(event: *mut c_void, bit: u8) {
    let page = &mut *ptr::addr_of_mut!(APPROVAL);
    if page.visible && !page.submitted && core_pages::clicked(event) {
        page.selected ^= bit;
    }
}

unsafe extern "C" fn toggle_cubes(event: *mut c_void) {
    toggle_grant(event, crate::connect::grants::CUBES);
}
unsafe extern "C" fn toggle_browse(event: *mut c_void) {
    toggle_grant(event, crate::connect::grants::BROWSE);
}
unsafe extern "C" fn toggle_upload(event: *mut c_void) {
    toggle_grant(event, crate::connect::grants::UPLOAD);
}
unsafe extern "C" fn toggle_change(event: *mut c_void) {
    toggle_grant(event, crate::connect::grants::CHANGE);
}
unsafe extern "C" fn toggle_themes(event: *mut c_void) {
    toggle_grant(event, crate::connect::grants::THEMES);
}
unsafe extern "C" fn toggle_terminal(event: *mut c_void) {
    toggle_grant(event, crate::connect::grants::TERMINAL);
}
#[cfg(chaos_application_service)]
unsafe extern "C" fn toggle_captures(event: *mut c_void) {
    toggle_grant(event, crate::connect::grants::CAPTURES);
}

unsafe extern "C" fn submit_selected(event: *mut c_void) {
    let selected = (*ptr::addr_of!(APPROVAL)).selected;
    apply_grants(event, selected);
}

unsafe extern "C" fn deny(event: *mut c_void) {
    apply_choice(event, Permission::Deny);
}
