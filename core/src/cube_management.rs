//! Wearable management for approved Cube deployments. The intake task owns I/O.

use crate::{
    components, core_pages,
    cube_intake::{self, ModuleState, Switch, COUNT},
    platform, ui,
};
use chaos_ui::{Backend, InfoCardSpec};
use core::{ffi::c_void, ptr};

pub(crate) const PAGE_ID: u16 = 7;
const ROWS: usize = 3;
const BACK_ICON: &[u8] = concat!(env!("CHAOS_ASSET_DIR"), "/nav_back.bin\0").as_bytes();

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    List(usize),
    Details { offset: usize, index: usize },
    Confirm { offset: usize, index: usize },
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct View {
    screen: Screen,
    states: [Option<ModuleState>; ROWS],
    switch: Option<Switch>,
}

struct Page {
    root: *mut c_void,
    body: *mut c_void,
    clock: *mut c_void,
    timer: *mut c_void,
    visible: bool,
    screen: Screen,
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
            screen: Screen::List(0),
            view: None,
        }
    }

    unsafe fn pause(&mut self) {
        self.visible = false;
        if let Screen::Confirm { offset, index } = self.screen {
            self.screen = Screen::Details { offset, index };
        }
        if !self.timer.is_null() {
            platform::lv_timer_del(self.timer);
            self.timer = ptr::null_mut();
        }
    }
}

// The native page, timer and click callbacks run on the UI owner.
static mut PAGE: Page = Page::new();

pub(crate) unsafe extern "C" fn open(event: *mut c_void) {
    if core_pages::clicked(event) {
        core_pages::open(PAGE_ID);
    }
}

pub(crate) extern "C" fn on_create(_: *mut c_void, root: *mut c_void, _: *mut c_void) -> i32 {
    unsafe {
        let page = &mut *ptr::addr_of_mut!(PAGE);
        page.pause();
        *page = Page::new();
        page.root = root;
        if !root.is_null() {
            ui::add_image(root, BACK_ICON, 6, 6);
            page.clock = chaos_ui::titled_header(
                &components::backend(),
                &ui::overlay_backend(),
                root,
                "模块管理\0".as_bytes(),
                back,
            )
            .clock;
        }
    }
    0
}

pub(crate) extern "C" fn on_resume(_: *mut c_void) -> i32 {
    unsafe {
        let page = &mut *ptr::addr_of_mut!(PAGE);
        if !page.root.is_null() {
            page.visible = true;
            if page.timer.is_null() {
                page.timer = platform::lv_timer_create(tick, 250, ptr::null_mut());
            }
            refresh(page);
        }
    }
    0
}

pub(crate) extern "C" fn on_pause(_: *mut c_void) -> i32 {
    unsafe {
        (*ptr::addr_of_mut!(PAGE)).pause();
    }
    0
}

pub(crate) extern "C" fn on_destroy(page: *mut c_void) -> i32 {
    on_pause(page);
    unsafe {
        ptr::addr_of_mut!(PAGE).write(Page::new());
    }
    0
}

unsafe extern "C" fn tick(timer: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if page.visible && page.timer == timer {
        refresh(page);
    }
}

unsafe fn refresh(page: &mut Page) {
    if !page.clock.is_null() {
        let mut clock = *b"--:--\0";
        ui::format_clock(&mut clock);
        platform::lvx_label_set_text(page.clock, clock.as_ptr());
    }
    let (listed, count) = listed_modules();
    // A module without a deployment is not part of the list. A detail page for
    // one that just lost it (delete, phone stop) returns to the list instead of
    // showing a placeholder that cannot be used.
    page.screen = match page.screen {
        Screen::List(offset) => Screen::List(clamp_offset(offset, count)),
        Screen::Details { offset, index } if listed[..count].contains(&index) => {
            Screen::Details {
                offset: clamp_offset(offset, count),
                index,
            }
        }
        Screen::Confirm { offset, index } if listed[..count].contains(&index) => {
            Screen::Confirm {
                offset: clamp_offset(offset, count),
                index,
            }
        }
        _ => Screen::List(0),
    };
    let states = match page.screen {
        Screen::List(offset) => core::array::from_fn(|row| {
            listed[..count]
                .get(offset + row)
                .and_then(|&index| cube_intake::watch_module(index))
                .map(|(_, state)| state)
        }),
        Screen::Details { index, .. } | Screen::Confirm { index, .. } => [
            cube_intake::watch_module(index).map(|(_, state)| state),
            None,
            None,
        ],
    };
    let switch = match page.screen {
        Screen::List(_) => None,
        Screen::Details { index, .. } | Screen::Confirm { index, .. } => {
            cube_intake::watch_switch(index)
        }
    };
    let view = View {
        screen: page.screen,
        states,
        switch,
    };
    if page.view == Some(view) {
        return;
    }
    if !page.body.is_null() {
        platform::lvx_object_delete(page.body);
        page.body = ptr::null_mut();
    }
    let b = components::backend();
    if let Screen::Confirm { index, .. } = view.screen {
        // The Figma 40:423 frame is a full-page layout whose trash button sits on
        // the same row as the page header. Drawing it into the content container
        // would push it below the back button by the header height.
        let Some(((name, _), _)) = cube_intake::watch_module(index).zip(view.states[0]) else {
            return;
        };
        page.body = confirm_layer(&b, page.root);
        if page.body.is_null() {
            page.view = None;
            return;
        }
        render_confirm(&b, page.body, name);
        page.view = Some(view);
        return;
    }
    page.body = core_pages::body(page.root);
    if page.body.is_null() {
        page.view = None;
        return;
    }
    match view.screen {
        Screen::List(offset) => render_list(&b, page.body, offset, view.states),
        _ => {
            if let Screen::Details { index, .. } = view.screen {
                if let Some(((name, _), state)) =
                    cube_intake::watch_module(index).zip(view.states[0])
                {
                    render_details(&b, page.body, name, state, view.switch);
                }
            }
        }
    }
    page.view = Some(view);
}

/// Modules with a deployment, in approved order. Deleted modules drop out of
/// the list entirely.
fn listed_modules() -> ([usize; COUNT], usize) {
    let mut listed = [0; COUNT];
    let mut count = 0;
    for index in 0..COUNT {
        if cube_intake::deployed_module(index) {
            listed[count] = index;
            count += 1;
        }
    }
    (listed, count)
}

fn clamp_offset(offset: usize, count: usize) -> usize {
    let last = count.saturating_sub(1) / ROWS * ROWS;
    offset.min(last) / ROWS * ROWS
}

unsafe fn render_list(
    b: &Backend,
    body: *mut c_void,
    offset: usize,
    states: [Option<ModuleState>; ROWS],
) {
    let actions = [
        choose::<0> as unsafe extern "C" fn(*mut c_void),
        choose::<1>,
        choose::<2>,
    ];
    let mut y = 6;
    let (listed, count) = listed_modules();
    if count == 0 {
        chaos_ui::section_heading(b, body, y, "暂无可管理模块\0".as_bytes());
        return;
    }
    for (row, state) in states.into_iter().enumerate() {
        let Some(&index) = listed[..count].get(offset + row) else {
            continue;
        };
        if let Some(((name, _), state)) = cube_intake::watch_module(index).zip(state) {
            let item = InfoCardSpec {
                y,
                title: name,
                value: status(state),
            };
            if let Some((_, height)) =
                chaos_ui::wrapping_info_card(b, body, item, Some(actions[row]))
            {
                y += height + 8;
            }
        }
    }
    for (available, title, action) in [
        (
            offset > 0,
            "上一页\0",
            previous as unsafe extern "C" fn(*mut c_void),
        ),
        (offset + ROWS < count, "下一页\0", next),
    ] {
        if available {
            chaos_ui::action_card_with_height(b, body, y, 70, title.as_bytes(), Some(action));
            y += 78;
        }
    }
    chaos_ui::list_spacer(b, body, y, 12);
}

unsafe fn render_details(
    b: &Backend,
    body: *mut c_void,
    name: &[u8],
    state: ModuleState,
    switch: Option<Switch>,
) {
    let top = if switch.is_none() { 6 } else { 120 };
    if let Some(switch) = switch {
        // The switch is the whole enable/disable control. A pending request
        // shows its target position but cannot be tapped again.
        let (on, callback) = match switch {
            Switch::On => (true, Some(stop_switch as unsafe extern "C" fn(*mut c_void))),
            Switch::Off => (false, Some(start_switch as unsafe extern "C" fn(*mut c_void))),
            Switch::Enabling => (true, None),
            Switch::Disabling => (false, None),
        };
        chaos_ui::toggle_card(b, body, 6, "开启\0".as_bytes(), on, callback);
    }
    let spec = InfoCardSpec {
        y: top,
        title: name,
        value: status(state),
    };
    let Some((_, height)) = chaos_ui::wrapping_info_card(b, body, spec, None) else {
        return;
    };
    let y = top + height + 8;
    if state.can_remove() && switch.is_some() {
        chaos_ui::action_card_with_height(
            b,
            body,
            y,
            70,
            "删除部署文件，释放空间\0".as_bytes(),
            Some(confirm),
        );
    }
}

/// Full-page layer starting at the page header origin, so the shared delete
/// frame keeps its absolute Figma coordinates and its trash button stays on the
/// same row as the back button.
unsafe fn confirm_layer(b: &Backend, root: *mut c_void) -> *mut c_void {
    let layer = (b.object_create)(root);
    if layer.is_null() {
        return layer;
    }
    // A bare object keeps the firmware theme's card surface, which would cover
    // the page header. Flattening removes that style so the header, clock and
    // back button stay visible while the shared delete frame keeps the page
    // coordinates it was measured in.
    (b.object_flatten)(layer);
    (b.object_set_size)(layer, chaos_ui::THEME.screen_w, chaos_ui::THEME.screen_h);
    (b.object_align)(layer, chaos_ui::ALIGN_TOP_LEFT, 0, 0);
    (b.object_clear_flag)(
        layer,
        chaos_ui::FLAG_CLICKABLE | chaos_ui::FLAG_SCROLLABLE | chaos_ui::FLAG_EVENT_BUBBLE,
    );
    layer
}

/// Figma 40:423's delete page through the shared component: the trash button
/// confirms, the header back cancels. The module name is live content below the
/// prompt, matching the file manager's target line.
unsafe fn render_confirm(b: &Backend, body: *mut c_void, name: &[u8]) {
    chaos_ui::delete_confirmation(
        b,
        &components::image_backend(),
        body,
        concat!(env!("CHAOS_ASSET_DIR"), "/delete_confirm.bin\0")
            .as_bytes()
            .as_ptr()
            .cast(),
        concat!(env!("CHAOS_ASSET_DIR"), "/delete_symbol.bin\0")
            .as_bytes()
            .as_ptr()
            .cast(),
        Some(remove),
    );
    chaos_ui::label(
        b,
        body,
        chaos_ui::LabelSpec {
            text: name,
            size: 24,
            x: 20,
            y: 354,
            ..Default::default()
        },
    );
}

fn status(state: ModuleState) -> &'static [u8] {
    match state {
        ModuleState::Starting => "正在读取\0",
        ModuleState::Unavailable => "模块服务启动失败\0",
        ModuleState::Disabled => "未部署，可由手机投递\0",
        ModuleState::Installed => "已投递，未启用\0",
        ModuleState::Working => "正在处理\0",
        ModuleState::Active => "已启用\0",
        ModuleState::CleanupPending => "正在回收部署空间\0",
        ModuleState::RestartRequired => "需重启恢复\0",
        ModuleState::StopFailed => "停用失败，可重试\0",
    }
    .as_bytes()
}

fn active(event: *mut c_void, page: &Page) -> bool {
    page.visible
        && page.view.is_some_and(|view| view.screen == page.screen)
        && core_pages::clicked(event)
}

unsafe extern "C" fn choose<const ROW: usize>(event: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if let Screen::List(offset) = page.screen {
        let (listed, count) = listed_modules();
        if offset + ROW < count && active(event, page) {
            page.screen = Screen::Details {
                offset,
                index: listed[offset + ROW],
            };
        }
    }
}

unsafe extern "C" fn previous(event: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if let Screen::List(offset) = page.screen {
        if offset >= ROWS && active(event, page) {
            page.screen = Screen::List(offset - ROWS);
        }
    }
}

unsafe extern "C" fn next(event: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if let Screen::List(offset) = page.screen {
        let (_, count) = listed_modules();
        if offset + ROWS < count && active(event, page) {
            page.screen = Screen::List(offset + ROWS);
        }
    }
}

unsafe extern "C" fn start_switch(event: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if let Screen::Details { index, .. } = page.screen {
        if active(event, page) {
            cube_intake::request_watch_start(index);
        }
    }
}

unsafe extern "C" fn stop_switch(event: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if let Screen::Details { index, .. } = page.screen {
        if active(event, page) {
            cube_intake::request_watch_stop(index);
        }
    }
}

unsafe extern "C" fn confirm(event: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if let Screen::Details { offset, index } = page.screen {
        if active(event, page)
            && cube_intake::watch_module(index).is_some_and(|(_, state)| state.can_remove())
        {
            page.screen = Screen::Confirm { offset, index };
        }
    }
}

unsafe extern "C" fn remove(event: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if let Screen::Confirm { offset, index } = page.screen {
        if active(event, page) {
            cube_intake::request_watch_remove(index);
            page.screen = Screen::Details { offset, index };
        }
    }
}

unsafe extern "C" fn back(event: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if page.visible && core_pages::clicked(event) {
        match page.screen {
            Screen::List(_) => {
                platform::activity_page_back();
            }
            Screen::Details { offset, .. } => page.screen = Screen::List(offset),
            Screen::Confirm { offset, index } => page.screen = Screen::Details { offset, index },
        }
    }
}
