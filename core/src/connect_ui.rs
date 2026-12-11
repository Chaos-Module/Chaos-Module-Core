//! Native ChaosConnect pages. The UI owns controls and submits session choices.

use crate::{
    app::FirmwarePageDescriptor,
    components,
    connect::p67::{self, Permission, Status},
    core_pages, platform, ui,
};
use chaos_ui::InfoCardSpec;
use core::{ffi::c_void, ptr};

pub(crate) const CONNECT_ID: u16 = 5;
pub(crate) const APPROVAL_ID: u16 = 6;
const BACK_ICON: &[u8] = concat!(env!("CHAOS_ASSET_DIR"), "/nav_back.bin\0").as_bytes();
const UPDATE_MS: u32 = 250;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Approval {
    Missing,
    Waiting,
    Submitted,
    Resolved(Permission),
    Closed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Connect {
        enabled: bool,
        status: &'static [u8],
        waiting: bool,
    },
    Approval(Approval),
}

struct Page {
    root: *mut c_void,
    body: *mut c_void,
    clock: *mut c_void,
    timer: *mut c_void,
    visible: bool,
    supported: bool,
    failed: bool,
    epoch: Option<u32>,
    submitted: bool,
    view: Option<View>,
}

impl Page {
    const fn new() -> Self {
        Self {
            root: ptr::null_mut(),
            body: ptr::null_mut(),
            clock: ptr::null_mut(),
            timer: ptr::null_mut(),
            visible: false,
            supported: false,
            failed: false,
            epoch: None,
            submitted: false,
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
        core_pages::open_from(CONNECT_ID, event);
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
            if approval {
                page.epoch = p67::pending();
            }
            if !root.is_null() {
                let title = if approval {
                    "App 权限\0"
                } else {
                    "Connect\0"
                };
                ui::add_image(root, BACK_ICON, 6, 6);
                let header = chaos_ui::titled_header(
                    &components::backend(),
                    &ui::overlay_backend(),
                    root,
                    title.as_bytes(),
                    ui::back_clicked,
                );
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
        refresh(state, false);
    }
}

unsafe extern "C" fn approval_tick(timer: *mut c_void) {
    let state = &mut *ptr::addr_of_mut!(APPROVAL);
    if state.visible && state.timer == timer {
        refresh(state, true);
    }
}

unsafe fn refresh(page: &mut Page, approval: bool) {
    if !page.clock.is_null() {
        let mut clock = *b"--:--\0";
        ui::format_clock(&mut clock);
        platform::lvx_label_set_text(page.clock, clock.as_ptr());
    }
    let view = if approval {
        View::Approval(match page.epoch {
            None => Approval::Missing,
            Some(epoch) => match p67::resolved(epoch) {
                Some(choice) => Approval::Resolved(choice),
                None if p67::pending() != Some(epoch) => Approval::Closed,
                None if page.submitted => Approval::Submitted,
                None => Approval::Waiting,
            },
        })
    } else {
        let enabled = p67::enabled();
        let waiting = p67::pending().is_some();
        let status = if !page.supported {
            "固件不支持\0"
        } else if page.failed {
            "启动失败\0"
        } else if waiting {
            "等待确认\0"
        } else {
            match p67::status() {
                Status::Off if enabled => "正在开启\0",
                Status::Off => "未连接\0",
                Status::Starting if !enabled => "正在关闭\0",
                Status::Starting => "正在开启\0",
                Status::Listening if !enabled => "正在关闭\0",
                Status::Listening => "等待手机连接\0",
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
    page.body = core_pages::body(page.root);
    if page.body.is_null() {
        page.view = None;
        return;
    }
    let b = components::backend();
    match view {
        View::Connect {
            enabled,
            status,
            waiting,
        } => {
            let toggle = (page.supported && p67::status() != Status::RecoveryRequired)
                .then_some(toggle_connection as unsafe extern "C" fn(*mut c_void));
            chaos_ui::compact_toggle_card(&b, page.body, 13, "启用\0".as_bytes(), enabled, toggle);
            chaos_ui::section_heading(&b, page.body, 100, "状态显示\0".as_bytes());
            chaos_ui::info_card(
                &b,
                page.body,
                InfoCardSpec {
                    y: 149,
                    title: "连接状态\0".as_bytes(),
                    value: status,
                },
            );
            chaos_ui::section_heading(&b, page.body, 273, "权限控制\0".as_bytes());
            let title = if waiting {
                "确认连接\0"
            } else {
                "App 权限\0"
            };
            components::route_action(
                page.body,
                322,
                70,
                title.as_bytes(),
                APPROVAL_ID,
                open_approval,
            );
        }
        View::Approval(approval) => {
            let value = match approval {
                Approval::Missing => "暂无连接请求\0",
                Approval::Waiting => "仅本次连接\0",
                Approval::Submitted => "正在确认\0",
                Approval::Resolved(Permission::Deny) => "已拒绝连接\0",
                Approval::Resolved(Permission::Read) => "已允许查看\0",
                Approval::Resolved(Permission::Transfer) => "已允许投递\0",
                Approval::Closed => "连接请求已结束\0",
            };
            chaos_ui::info_card(
                &b,
                page.body,
                InfoCardSpec {
                    y: 1,
                    title: "连接请求\0".as_bytes(),
                    value: value.as_bytes(),
                },
            );
            if approval == Approval::Waiting {
                for (y, title, action) in [
                    (
                        121,
                        "允许投递模块\0",
                        allow_transfer as unsafe extern "C" fn(*mut c_void),
                    ),
                    (199, "仅查看模块状态\0", allow_read),
                    (277, "拒绝连接\0", deny),
                ] {
                    chaos_ui::action_card_with_height(
                        &b,
                        page.body,
                        y,
                        70,
                        title.as_bytes(),
                        Some(action),
                    );
                }
            }
        }
    }
    page.view = Some(view);
}

unsafe extern "C" fn toggle_connection(event: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(CONNECT);
    if page.visible && core_pages::clicked(event) {
        page.failed = !p67::set_enabled(!p67::enabled());
    }
}

unsafe extern "C" fn open_approval(event: *mut c_void) {
    if core_pages::clicked(event) && (*ptr::addr_of!(CONNECT)).visible {
        core_pages::open_from(APPROVAL_ID, event);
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

unsafe extern "C" fn allow_transfer(event: *mut c_void) {
    apply_choice(event, Permission::Transfer);
}
unsafe extern "C" fn allow_read(event: *mut c_void) {
    apply_choice(event, Permission::Read);
}
unsafe extern "C" fn deny(event: *mut c_void) {
    apply_choice(event, Permission::Deny);
}
