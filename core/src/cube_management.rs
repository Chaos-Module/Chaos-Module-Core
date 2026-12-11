//! Wearable management for approved Cube deployments. The intake task owns I/O.

use crate::{
    components, core_pages,
    cube_intake::{self, ModuleState, Switch, COUNT},
    platform, ui,
};
use chaos_ui::{Backend, InfoCardSpec, RetainedInfoCard};
use core::{ffi::c_void, ptr};

#[cfg(chaos_target_generated)]
use crate::page_transition::{ContentLayer, PageTransition};
#[cfg(chaos_target_generated)]
mod transition;

pub(crate) const PAGE_ID: u16 = 7;
const ROWS: usize = 3;
const BACK_ICON: &[u8] = concat!(env!("CHAOS_ASSET_DIR"), "/nav_back.bin\0").as_bytes();

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    List(usize),
    Details { offset: usize, index: usize },
    Confirm { offset: usize, index: usize },
}

impl Screen {
    fn moves_forward_to(self, next: Self) -> bool {
        match (self, next) {
            (Self::List(old), Self::List(new)) => new > old,
            (Self::List(_), Self::Details { .. }) | (Self::Details { .. }, Self::Confirm { .. }) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct View {
    screen: Screen,
    indices: [Option<usize>; ROWS],
    states: [Option<ModuleState>; ROWS],
    switch: Option<Switch>,
    has_next: bool,
}

struct Page {
    root: *mut c_void,
    body: *mut c_void,
    clock: *mut c_void,
    timer: *mut c_void,
    navigation_timer: *mut c_void,
    visible: bool,
    screen: Screen,
    view: Option<View>,
    details: Option<DetailsUi>,
    list: Option<ListUi>,
    parked: Option<ParkedList>,
    #[cfg(chaos_target_generated)]
    transition: Option<transition::Transition>,
    #[cfg(chaos_target_generated)]
    paging: Option<Paging>,
    skip_transition: bool,
}

struct ParkedList {
    surface: *mut c_void,
    clock: *mut c_void,
    offset: usize,
    list: ListUi,
}

struct ListRow {
    index: usize,
    state: ModuleState,
    card: RetainedInfoCard,
    y: i32,
}

struct ListUi {
    content: *mut c_void,
    #[cfg(chaos_target_generated)]
    layer: Option<ContentLayer>,
    rows: [Option<ListRow>; ROWS],
    previous: *mut c_void,
    next: *mut c_void,
    empty: *mut c_void,
    spacer: *mut c_void,
}

#[cfg(chaos_target_generated)]
struct Paging {
    previous: ListUi,
    previous_offset: usize,
    motion: PageTransition,
}

struct DetailsUi {
    content: *mut c_void,
    toggle: Option<chaos_ui::ToggleCard>,
    info: Option<RetainedInfoCard>,
    entry: Option<(chaos_ui::InfoCard, i32)>,
    remove: *mut c_void,
}

impl DetailsUi {
    fn info_y(&self) -> i32 {
        if self.toggle.is_none() { 6 } else { 120 }
    }

    unsafe fn set_switch(&mut self, state: Switch) {
        let Some(toggle) = self.toggle.as_mut() else { return; };
        if !toggle.surface.is_null() {
            if matches!(state, Switch::On | Switch::Off) {
                platform::lvx_object_add_flag(toggle.surface, platform::LV_OBJ_FLAG_CLICKABLE);
            } else {
                platform::lv_obj_clear_flag(toggle.surface, platform::LV_OBJ_FLAG_CLICKABLE);
            }
        }
        if let Some(switch) = toggle.switch.as_mut() {
            components::switch_to(switch, matches!(state, Switch::On | Switch::Enabling));
        }
    }
}

impl Page {
    const fn new() -> Self {
        Self {
            root: ptr::null_mut(),
            body: ptr::null_mut(),
            clock: ptr::null_mut(),
            timer: ptr::null_mut(),
            navigation_timer: ptr::null_mut(),
            visible: false,
            screen: Screen::List(0),
            view: None,
            details: None,
            list: None,
            parked: None,
            #[cfg(chaos_target_generated)]
            transition: None,
            #[cfg(chaos_target_generated)]
            paging: None,
            skip_transition: false,
        }
    }

    unsafe fn pause(&mut self) {
        #[cfg(chaos_target_generated)]
        self.finish_paging();
        #[cfg(chaos_target_generated)]
        if let Some(transition) = self.transition.take() {
            self.skip_transition = transition.finish();
        }
        #[cfg(chaos_target_generated)]
        crate::motion::settle_tree(self.root);
        self.visible = false;
        if let Screen::Confirm { offset, index } = self.screen {
            self.screen = Screen::Details { offset, index };
        }
        if !self.timer.is_null() {
            platform::lv_timer_del(self.timer);
            self.timer = ptr::null_mut();
        }
        self.cancel_navigation();
    }

    unsafe fn cancel_navigation(&mut self) {
        let timer = core::mem::replace(&mut self.navigation_timer, ptr::null_mut());
        if !timer.is_null() {
            platform::lv_timer_del(timer);
        }
    }

    unsafe fn navigate(&mut self, screen: Screen) {
        self.screen = screen;
        if self.navigation_timer.is_null() {
            // Defer tree changes until after the event dispatch returns.
            self.navigation_timer = platform::lv_timer_create(navigation_tick, 16, ptr::null_mut());
        }
    }

    #[cfg(chaos_target_generated)]
    unsafe fn finish_paging(&mut self) {
        if let Some(paging) = self.paging.take() {
            paging.motion.finish();
            paging.previous.delete();
        }
    }

    #[cfg(chaos_target_generated)]
    unsafe fn change_list_page(&mut self, from: usize, to: usize, view: View) -> bool {
        let b = components::backend();
        if let Some(paging) = self.paging.as_mut().filter(|paging| paging.previous_offset == to) {
            let Some(current) = self.list.as_mut() else { return false; };
            core::mem::swap(current, &mut paging.previous);
            paging.previous_offset = from;
            paging.motion.redirect(!paging.motion.going_forward());
            current.update(&b, to, view);
            self.view = Some(view);
            return true;
        }
        self.finish_paging();
        let Some(previous) = self.list.take() else { return false; };
        let Some(mut incoming) = ListUi::create(self.body) else {
            self.list = Some(previous);
            return false;
        };
        incoming.update(&b, to, view);
        let forward = to > from;
        let motion = previous.layer.zip(incoming.layer).and_then(|(lower, upper)| {
            PageTransition::with_layers(lower.pair(upper, forward, true), forward, None, paging_tick)
        });
        if let Some(motion) = motion {
            self.paging = Some(Paging { previous, previous_offset: from, motion });
        } else {
            previous.delete();
        }
        self.list = Some(incoming);
        self.view = Some(view);
        true
    }

    unsafe fn accept_details_action(&mut self) -> bool {
        #[cfg(chaos_target_generated)]
        if let Some(route) = self.transition.as_ref() {
            if !route.accepts_details_action() { return false; }
            self.transition.take().unwrap().finish();
        }
        true
    }

    #[cfg(chaos_target_generated)]
    unsafe fn match_card(&mut self, index: usize, forward: bool) -> bool {
        if crate::motion::reduced_motion() { return false; }
        let Some(parked) = self.parked.as_ref() else { return false; };
        let Some(details) = self.details.as_ref() else { return false; };
        let Some(to_card) = details.info.as_ref() else { return false; };
        let Some(row) = parked.list.rows.iter().flatten().find(|row| row.index == index) else {
            return false;
        };
        let Some(from) = transition::Endpoint::visible(
            parked.list.content, &row.card.info, row.y, row.card.occupied_height(),
        ) else { return false; };
        let Some(to) = transition::Endpoint::visible(
            details.content, &to_card.info, details.info_y(), to_card.occupied_height(),
        ) else { return false; };
        let Some((name, state)) = cube_intake::watch_module(index) else { return false; };
        self.transition = transition::Transition::begin(
            self.root, parked.surface, self.body, from, to, name, status(state), forward, matched_tick,
        );
        self.transition.is_some()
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
        #[cfg(chaos_target_generated)]
        crate::motion::forget_tree((*ptr::addr_of!(PAGE)).root);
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

unsafe extern "C" fn navigation_tick(timer: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if page.visible && page.navigation_timer == timer && !timer.is_null() {
        page.cancel_navigation();
        refresh(page);
    }
}

#[cfg(chaos_target_generated)]
unsafe extern "C" fn matched_tick(timer: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    let Some(pair) = page.transition.as_mut() else { return; };
    if !page.visible || timer != pair.timer { return; }
    if crate::motion::reduced_motion() || pair.advance() {
        page.skip_transition = page.transition.take().unwrap().finish();
        refresh(page);
    }
}

#[cfg(chaos_target_generated)]
unsafe extern "C" fn paging_tick(timer: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    let Some(paging) = page.paging.as_mut() else { return; };
    if page.visible && timer == paging.motion.timer && paging.motion.advance() {
        page.finish_paging();
    }
}

unsafe fn refresh(page: &mut Page) {
    page.cancel_navigation();
    update_clock(page);
    #[cfg(chaos_target_generated)]
    if let Some(transition) = page.transition.as_mut() {
        if matches!(page.screen, Screen::List(_)) {
            transition.reverse();
        }
        return;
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
    // Identity matters even if newly inserted/replaced rows have the same
    // states as the old rows. Otherwise a restored module stays invisible.
    let indices = match page.screen {
        Screen::List(offset) => core::array::from_fn(|row| listed[..count].get(offset + row).copied()),
        Screen::Details { index, .. } | Screen::Confirm { index, .. } => [Some(index), None, None],
    };
    let states = indices.map(|index| index.and_then(cube_intake::watch_module).map(|(_, state)| state));
    let switch = match page.screen {
        Screen::List(_) => None,
        Screen::Details { index, .. } | Screen::Confirm { index, .. } => {
            cube_intake::watch_switch(index)
        }
    };
    let view = View {
        screen: page.screen,
        indices,
        states,
        switch,
        has_next: matches!(page.screen, Screen::List(offset) if offset + ROWS < count),
    };
    if page.view == Some(view) {
        return;
    }
    let old_screen = page.view.map(|old| old.screen);
    #[cfg(chaos_target_generated)]
    if let (Some(Screen::List(from)), Screen::List(to)) = (old_screen, view.screen) {
        if from != to && page.change_list_page(from, to, view) { return; }
    }
    if old_screen == Some(view.screen) {
        if let (Screen::List(offset), Some(list)) = (view.screen, page.list.as_mut()) {
            list.update(&components::backend(), offset, view);
            page.view = Some(view);
            return;
        }
    }
    #[cfg(chaos_target_generated)]
    page.finish_paging();
    if let Screen::Details { index, .. } = view.screen {
        let same_details = page.view.is_some_and(|old| {
            matches!(old.screen, Screen::Details { index: current, .. } if current == index)
                && old.switch.is_some() == view.switch.is_some()
        });
        if same_details {
            if let (Some(details), Some(((name, _), state))) =
                (page.details.as_mut(), cube_intake::watch_module(index).zip(view.states[0]))
            {
                if let Some(switch) = view.switch {
                    details.set_switch(switch);
                }
                if page.view.is_some_and(|old| old.states != view.states) {
                    render_detail_cards(&components::backend(), details, index, name, state);
                }
                page.view = Some(view);
                return;
            }
        }
    }
    let skip_transition = core::mem::take(&mut page.skip_transition);
    #[cfg(chaos_target_generated)]
    if !skip_transition {
        if let (Some(Screen::Details { index, .. }), Screen::List(offset)) = (old_screen, view.screen) {
            if view.indices.contains(&Some(index))
                && page.parked.as_ref().is_some_and(|parked| parked.offset == offset)
                && page.match_card(index, false)
            {
                return;
            }
        }
    }
    page.details = None;
    let b = components::backend();
    if !page.body.is_null() {
        // Park the existing scroll container when opening a detail page.
        // Its original scroll position remains available on Back.
        if let (Some(Screen::List(offset)), true, Some(list)) = (
            old_screen,
            !matches!(view.screen, Screen::List(_)),
            page.list.take(),
        ) {
            #[cfg(chaos_target_generated)]
            crate::motion::settle_tree(page.body);
            (b.object_add_flag)(page.body, chaos_ui::FLAG_HIDDEN);
            page.parked = Some(ParkedList { surface: page.body, clock: page.clock, offset, list });
        } else {
            platform::lvx_object_delete(page.body);
        }
        page.clock = ptr::null_mut();
        page.body = ptr::null_mut();
    }
    if let Screen::List(offset) = view.screen {
        if let Some(parked) = page.parked.take() {
            if offset == parked.offset {
                page.body = parked.surface;
                page.clock = parked.clock;
                let mut list = parked.list;
                list.update(&b, offset, view);
                page.list = Some(list);
                (b.object_clear_flag)(page.body, chaos_ui::FLAG_HIDDEN);
                update_clock(page);
                page.view = Some(view);
                #[cfg(chaos_target_generated)]
                if !skip_transition { components::reveal_page(page.body, false); }
                return;
            }
            platform::lvx_object_delete(parked.surface);
        }
    }
    // Each screen owns a complete shared surface, including its header. The
    // confirmation must replace the management header, not overlay it.
    page.body = chaos_ui::page_surface(&b, page.root);
    if page.body.is_null() {
        page.view = None;
        return;
    }
    let title = match view.screen {
        Screen::Confirm { .. } => "删除模块\0",
        _ => "模块管理\0",
    };
    ui::add_image(page.body, BACK_ICON, 6, 6);
    page.clock = chaos_ui::titled_header(
        &b, &ui::overlay_backend(), page.body, title.as_bytes(), back,
    ).clock;
    update_clock(page);
    match view.screen {
        Screen::Confirm { index, .. } => {
            if let Some((name, state)) = cube_intake::watch_module(index) {
                render_confirm(&b, page.body, name, state.can_remove());
            }
        }
        Screen::List(offset) => {
            let Some(mut list) = ListUi::create(page.body) else {
                page.view = None;
                return;
            };
            list.update(&b, offset, view);
            page.list = Some(list);
        }
        Screen::Details { index, .. } => {
            let content = core_pages::body(page.body);
            if content.is_null() {
                page.view = None;
                return;
            }
            if let Some(((name, _), state)) = cube_intake::watch_module(index).zip(view.states[0]) {
                let toggle = view.switch.map(|switch| {
                    chaos_ui::toggle_card(
                        &b, content, 6, "开启\0".as_bytes(),
                        matches!(switch, Switch::On | Switch::Enabling), Some(toggle_module),
                    )
                });
                let mut details = DetailsUi {
                    content, toggle, info: None, entry: None, remove: ptr::null_mut(),
                };
                if let Some(switch) = view.switch { details.set_switch(switch); }
                render_detail_cards(&b, &mut details, index, name, state);
                page.details = Some(details);
            }
        }
    }
    page.view = Some(view);
    #[cfg(chaos_target_generated)]
    if let Some(old) = old_screen.filter(|&old| old != view.screen) {
        let matched = match (old, view.screen) {
            (Screen::List(_), Screen::Details { index, .. }) => page.match_card(index, true),
            _ => false,
        };
        if !matched && !skip_transition {
            components::reveal_page(page.body, old.moves_forward_to(view.screen));
        }
    }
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

impl ListUi {
    unsafe fn create(surface: *mut c_void) -> Option<Self> {
        #[cfg(chaos_target_generated)]
        let layer = ContentLayer::create(surface);
        #[cfg(chaos_target_generated)]
        let content = match layer {
            Some(layer) => layer.list(),
            None => core_pages::body(surface),
        };
        #[cfg(not(chaos_target_generated))]
        let content = core_pages::body(surface);
        if content.is_null() {
            #[cfg(chaos_target_generated)]
            if let Some(layer) = layer { platform::lvx_object_delete(layer.clip); }
            return None;
        }
        Some(Self {
            content,
            #[cfg(chaos_target_generated)]
            layer,
            rows: core::array::from_fn(|_| None),
            previous: ptr::null_mut(),
            next: ptr::null_mut(),
            empty: ptr::null_mut(),
            spacer: ptr::null_mut(),
        })
    }

    #[cfg(chaos_target_generated)]
    unsafe fn delete(self) {
        platform::lvx_object_delete(self.layer.map_or(self.content, |layer| layer.clip));
    }

    unsafe fn update(&mut self, b: &Backend, offset: usize, view: View) {
        let mut previous = core::mem::replace(&mut self.rows, core::array::from_fn(|_| None));
        let mut y = 6;
        for (slot, (index, state)) in self.rows.iter_mut().zip(view.indices.into_iter().zip(view.states)) {
            let Some((index, state)) = index.zip(state) else { continue; };
            if let Some(old) = previous.iter_mut().find(|old| old.as_ref().is_some_and(|row| row.index == index)) {
                *slot = old.take();
            } else if let Some((name, _)) = cube_intake::watch_module(index) {
                let spec = InfoCardSpec { y, title: name, value: status(state) };
                *slot = chaos_ui::retained_info_card(b, self.content, spec, Some(choose))
                    .map(|card| ListRow { index, state, card, y });
            }
            if let Some(row) = slot.as_mut() {
                if row.state != state && row.card.set_value(b, status(state)) {
                    row.state = state;
                }
                row.card.place(b, y);
                row.y = y;
                y += row.card.occupied_height() + 8;
            }
        }
        for row in previous.into_iter().flatten() {
            if !row.card.info.surface.is_null() {
                platform::lvx_object_delete(row.card.info.surface);
            }
        }
        if view.indices[0].is_none() {
            if self.empty.is_null() {
                self.empty = chaos_ui::section_heading(b, self.content, y, "暂无可管理模块\0".as_bytes());
            }
        } else {
            delete_handle(&mut self.empty);
        }
        y += pager(b, self.content, &mut self.previous, y, offset > 0, "上一页\0", previous_page);
        y += pager(b, self.content, &mut self.next, y, view.has_next, "下一页\0", next_page);
        if self.spacer.is_null() {
            self.spacer = chaos_ui::list_spacer(b, self.content, y, 12);
        } else {
            (b.object_align)(self.spacer, chaos_ui::ALIGN_TOP_LEFT, 0, y);
        }
    }
}

unsafe fn delete_handle(handle: &mut *mut c_void) {
    if !handle.is_null() {
        platform::lvx_object_delete(*handle);
        *handle = ptr::null_mut();
    }
}

unsafe fn pager(
    b: &Backend,
    content: *mut c_void,
    handle: &mut *mut c_void,
    y: i32,
    available: bool,
    title: &str,
    action: unsafe extern "C" fn(*mut c_void),
) -> i32 {
    if !available {
        delete_handle(handle);
        return 0;
    }
    if handle.is_null() {
        *handle = chaos_ui::action_card_with_height(b, content, y, 70, title.as_bytes(), Some(action));
    } else {
        (b.object_align)(*handle, chaos_ui::ALIGN_TOP_LEFT, chaos_ui::THEME.card_x, y);
    }
    78
}

unsafe fn render_detail_cards(
    b: &Backend,
    details: &mut DetailsUi,
    index: usize,
    name: &[u8],
    state: ModuleState,
) {
    if let Some((card, _)) = details.entry.take() {
        if !card.surface.is_null() { platform::lvx_object_delete(card.surface); }
    }
    delete_handle(&mut details.remove);
    if let Some(info) = details.info.take() {
        if !info.info.surface.is_null() { platform::lvx_object_delete(info.info.surface); }
    }
    let body = details.content;
    let top = details.info_y();
    let spec = InfoCardSpec {
        y: top,
        title: name,
        value: status(state),
    };
    let Some(info) = chaos_ui::retained_info_card(b, body, spec, None) else {
        return;
    };
    let mut y = top + info.occupied_height() + 8;
    details.info = Some(info);
    if crate::cube_runtime::active(index).is_some_and(|(module,_)|module.pages.is_some()) {
        let card = chaos_ui::action_card_parts(b, body, y, 70, "进入模块\0".as_bytes(), Some(enter));
        if !card.surface.is_null() { details.entry = Some((card, y)); }
        y+=78;
    }
    if state.can_remove() && details.toggle.is_some() {
        details.remove = chaos_ui::action_card_with_height(
            b,
            body,
            y,
            70,
            "删除部署文件\0".as_bytes(),
            Some(confirm),
        );
    }
}

unsafe fn update_clock(page: &Page) {
    if !page.clock.is_null() {
        let mut clock = *b"--:--\0";
        ui::format_clock(&mut clock);
        platform::lvx_label_set_text(page.clock, clock.as_ptr());
    }
}

/// Figma 37:395 / 40:423 through the shared components. Back cancels; only the
/// red trash button confirms. The centered target identifies the module.
unsafe fn render_confirm(b: &Backend, body: *mut c_void, name: &[u8], can_remove: bool) {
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
        can_remove.then_some(remove),
    );
    chaos_ui::label(
        b,
        body,
        chaos_ui::LabelSpec {
            text: name,
            size: 24,
            y: 354,
            color: chaos_ui::THEME.text_dim,
            centered: true,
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
    #[cfg(chaos_target_generated)]
    if page.paging.as_ref().is_some_and(|paging| unsafe {
        crate::motion::in_tree(platform::motion_event_object(event), paging.previous.content)
    }) { return false; }
    page.visible
        && page.view.is_some_and(|view| view.screen == page.screen)
        && core_pages::clicked(event)
}

unsafe extern "C" fn choose(event: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if let Screen::List(offset) = page.screen {
        if !active(event, page) { return; }
        let object = platform::motion_event_object(event);
        let index = page.list.as_ref().and_then(|list| {
            list.rows.iter().flatten().find(|row| row.card.info.surface == object).map(|row| row.index)
        });
        // Read the identity of the displayed row so a concurrent delivery
        // cannot change the destination under the user's finger.
        if let Some(index) = index.filter(|&index| cube_intake::deployed_module(index)) {
            page.navigate(Screen::Details { offset, index });
        }
    }
}

unsafe extern "C" fn previous_page(event: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if let Screen::List(offset) = page.screen {
        if offset >= ROWS && active(event, page) {
            page.navigate(Screen::List(offset - ROWS));
        }
    }
}

unsafe extern "C" fn next_page(event: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if let Screen::List(offset) = page.screen {
        let (_, count) = listed_modules();
        if offset + ROWS < count && active(event, page) {
            page.navigate(Screen::List(offset + ROWS));
        }
    }
}

unsafe extern "C" fn toggle_module(event: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if let Screen::Details { index, .. } = page.screen {
        if !active(event, page) || !page.accept_details_action() { return; }
        let submitted = match cube_intake::watch_switch(index) {
            Some(Switch::On) => cube_intake::request_watch_stop(index),
            Some(Switch::Off) => cube_intake::request_watch_start(index),
            _ => false,
        };
        if submitted { refresh(page); }
    }
}

unsafe extern "C" fn confirm(event: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if let Screen::Details { offset, index } = page.screen {
        if active(event, page)
            && cube_intake::watch_module(index).is_some_and(|(_, state)| state.can_remove())
            && page.accept_details_action()
        {
            page.navigate(Screen::Confirm { offset, index });
        }
    }
}

unsafe extern "C" fn remove(event: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if let Screen::Confirm { offset, index } = page.screen {
        if active(event, page) {
            // Stay on confirmation if a concurrent request made it ineligible.
            if cube_intake::request_watch_remove(index) {
                page.navigate(Screen::Details { offset, index });
            }
        }
    }
}

unsafe extern "C" fn back(event: *mut c_void) {
    if active(event, &*ptr::addr_of!(PAGE)) && !back_within_management() {
        core_pages::back();
    }
}

/// Return through the same history for touch buttons and app navigation.
pub(crate) unsafe fn back_within_management() -> bool {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if !page.visible { return false; }
    let previous = match page.screen {
        Screen::List(_) => return false,
        Screen::Details { offset, .. } => Screen::List(offset),
        Screen::Confirm { offset, index } => Screen::Details { offset, index },
    };
    page.navigate(previous);
    true
}

unsafe extern "C" fn enter(event:*mut c_void) {
    let page=&mut *ptr::addr_of_mut!(PAGE);
    if let Screen::Details {index,..}=page.screen {
        if active(event,page) && page.accept_details_action() {crate::cube_pages::open_module(index);}
    }
}

#[cfg(chaos_target_generated)]
pub(crate) unsafe fn module_source() -> Option<crate::page_transition::ModuleSource> {
    let details = (&*ptr::addr_of!(PAGE)).details.as_ref()?;
    let (card, y) = details.entry.as_ref()?;
    if card.surface.is_null() || card.title.is_null() { return None; }
    let anchor = chaos_ui::CardAnchor {
        y: y.saturating_sub(platform::list_scroll_y(details.content)), height: 70,
    };
    anchor.title_visible().then_some(crate::page_transition::ModuleSource {
        surface: card.surface, title: card.title, anchor,
    })
}
