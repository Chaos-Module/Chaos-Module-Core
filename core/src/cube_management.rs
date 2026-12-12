//! Wearable management for approved Cube deployments. The intake task owns I/O.

use crate::{
    components, core_pages,
    cube_intake::{self, ModuleState, Switch, COUNT},
    platform, ui,
};
use chaos_ui::{
    motion::{Mode, Preset},
    Backend, InfoCardSpec, RetainedInfoCard,
};
use core::{ffi::c_void, ptr};

#[cfg(chaos_target_generated)]
use crate::page_transition::{ContentLayer, PageTransition};
#[cfg(chaos_target_generated)]
mod transition;
mod reflow;
use reflow::{Item as LayoutItem, Track};

pub(crate) const PAGE_ID: u16 = 7;
const ROWS: usize = 3;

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
    #[cfg(chaos_target_generated)]
    reflow_timer: *mut c_void,
    #[cfg(chaos_target_generated)]
    reflow_ms: Option<u32>,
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
    position: Track,
    opacity: Track,
    awaiting_space: bool,
}

impl ListRow {
    unsafe fn set_hittable(&self, b: &Backend, enabled: bool) {
        if enabled {
            (b.object_add_flag)(self.card.info.surface, platform::LV_OBJ_FLAG_CLICKABLE);
        } else {
            (b.object_clear_flag)(self.card.info.surface, platform::LV_OBJ_FLAG_CLICKABLE);
        }
    }

    unsafe fn advance_opacity(&mut self, elapsed: u32) {
        if self.opacity.advance(elapsed) {
            reflow::opacity(&self.card.info, self.opacity.value());
        }
    }

    unsafe fn delete(self) {
        platform::lvx_object_delete(self.card.info.surface);
    }
}

struct ListUi {
    host: *mut c_void,
    content: *mut c_void,
    #[cfg(chaos_target_generated)]
    layer: Option<ContentLayer>,
    rows: [Option<ListRow>; ROWS],
    exiting: [Option<ListRow>; ROWS],
    previous: LayoutItem,
    next: LayoutItem,
    empty: *mut c_void,
    spacer: LayoutItem,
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
    entry: *mut c_void,
    remove: *mut c_void,
    spacer: *mut c_void,
}

impl DetailsUi {
    fn info_y(&self) -> i32 {
        ui::HEADER_H + if self.toggle.is_none() { 6 } else { 120 }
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
            #[cfg(chaos_target_generated)]
            reflow_timer: ptr::null_mut(),
            #[cfg(chaos_target_generated)]
            reflow_ms: None,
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
        {
            self.stop_reflow();
            self.advance_reflow(4_000);
            if let Some(parked) = self.parked.as_mut() {
                parked.list.advance_reflow(4_000);
            }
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

    #[cfg(chaos_target_generated)]
    unsafe fn stop_reflow(&mut self) {
        let timer = core::mem::replace(&mut self.reflow_timer, ptr::null_mut());
        if !timer.is_null() {
            platform::lv_timer_del(timer);
        }
    }

    #[cfg(chaos_target_generated)]
    unsafe fn schedule_reflow(&mut self) {
        let moving = self.list.as_ref().is_some_and(ListUi::reflowing)
            || self.paging.as_ref().is_some_and(|paging| paging.previous.reflowing());
        if !moving || !self.reflow_timer.is_null() {
            return;
        }
        self.reflow_ms = platform::motion_milliseconds();
        self.reflow_timer = platform::lv_timer_create(reflow_tick, 16, ptr::null_mut());
        if self.reflow_timer.is_null() {
            self.advance_reflow(4_000);
        }
    }

    #[cfg(chaos_target_generated)]
    unsafe fn advance_reflow(&mut self, elapsed: u32) -> bool {
        let mut moving = false;
        if let Some(list) = self.list.as_mut() {
            list.advance_reflow(elapsed);
            moving = list.reflowing();
        }
        if let Some(paging) = self.paging.as_mut() {
            paging.previous.advance_reflow(elapsed);
            moving |= paging.previous.reflowing();
        }
        moving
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
            self.schedule_reflow();
            return true;
        }
        self.finish_paging();
        let Some(previous) = self.list.take() else { return false; };
        let Some(mut incoming) = ListUi::create(previous.host) else {
            self.list = Some(previous);
            self.schedule_reflow();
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
        self.schedule_reflow();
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
            parked.list.content, &row.card.info,
            row.position.value() - ui::HEADER_H, row.card.occupied_height(),
        ) else { return false; };
        let Some(to) = transition::Endpoint::visible(
            details.content, &to_card.info, details.info_y() - ui::HEADER_H, to_card.occupied_height(),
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
            #[cfg(chaos_target_generated)]
            page.schedule_reflow();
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

#[cfg(chaos_target_generated)]
unsafe extern "C" fn reflow_tick(timer: *mut c_void) {
    let page = &mut *ptr::addr_of_mut!(PAGE);
    if !page.visible || timer.is_null() || timer != page.reflow_timer {
        return;
    }
    let now = platform::motion_milliseconds();
    let elapsed = now.zip(page.reflow_ms).map_or(16, |(now, last)| now.wrapping_sub(last));
    page.reflow_ms = now;
    let elapsed = if crate::motion::reduced_motion() { 4_000 } else { elapsed };
    if !page.advance_reflow(elapsed) {
        page.stop_reflow();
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
        Screen::Details { offset, .. } | Screen::Confirm { offset, .. } => {
            Screen::List(clamp_offset(offset, count))
        }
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
            #[cfg(chaos_target_generated)]
            page.schedule_reflow();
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
    #[cfg(chaos_target_generated)]
    page.stop_reflow();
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
                page.schedule_reflow();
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
        Screen::Details { .. } => "插件管理\0",
        Screen::List(_) => "模块管理\0",
    };
    match view.screen {
        Screen::Confirm { index, .. } => {
            page.clock = components::titled_header(page.body, title.as_bytes(), back).clock;
            if let Some((name, state)) = cube_intake::watch_module(index) {
                render_confirm(&b, page.body, name, state.can_remove());
            }
        }
        Screen::List(offset) => {
            let list_host = chaos_ui::page_surface(&b, page.body);
            if list_host.is_null() {
                page.view = None;
                return;
            }
            let Some(mut list) = ListUi::create(list_host) else {
                page.view = None;
                return;
            };
            list.update(&b, offset, view);
            page.list = Some(list);
            page.clock = components::titled_header(page.body, title.as_bytes(), back).clock;
        }
        Screen::Details { index, .. } => {
            let content = core_pages::scrolling_body(page.body);
            if content.is_null() {
                page.view = None;
                return;
            }
            page.clock = components::titled_header(page.body, title.as_bytes(), back).clock;
            if let Some(((name, _), state)) = cube_intake::watch_module(index).zip(view.states[0]) {
                let toggle = view.switch.map(|switch| {
                    chaos_ui::toggle_card(
                        &b, content, ui::HEADER_H + 6, "开启\0".as_bytes(),
                        matches!(switch, Switch::On | Switch::Enabling), Some(toggle_module),
                    )
                });
                let mut details = DetailsUi {
                    content, toggle, info: None, entry: ptr::null_mut(), remove: ptr::null_mut(),
                    spacer: ptr::null_mut(),
                };
                if let Some(switch) = view.switch { details.set_switch(switch); }
                render_detail_cards(&b, &mut details, index, name, state);
                page.details = Some(details);
            }
        }
    }
    update_clock(page);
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
            None => core_pages::scrolling_body(surface),
        };
        #[cfg(not(chaos_target_generated))]
        let content = core_pages::scrolling_body(surface);
        if content.is_null() {
            #[cfg(chaos_target_generated)]
            if let Some(layer) = layer { platform::lvx_object_delete(layer.clip); }
            return None;
        }
        Some(Self {
            host: surface,
            content,
            #[cfg(chaos_target_generated)]
            layer,
            rows: core::array::from_fn(|_| None),
            exiting: core::array::from_fn(|_| None),
            previous: LayoutItem::EMPTY,
            next: LayoutItem::EMPTY,
            empty: ptr::null_mut(),
            spacer: LayoutItem::EMPTY,
        })
    }

    #[cfg(chaos_target_generated)]
    unsafe fn delete(self) {
        platform::lvx_object_delete(self.layer.map_or(self.content, |layer| layer.clip));
    }

    unsafe fn update(&mut self, b: &Backend, offset: usize, view: View) {
        #[cfg(chaos_target_generated)]
        let mode = if self.spacer.object.is_null() || crate::motion::reduced_motion() {
            Mode::Reduced
        } else {
            Mode::Full
        };
        #[cfg(not(chaos_target_generated))]
        let mode = Mode::Reduced;
        let mut previous = core::mem::replace(&mut self.rows, core::array::from_fn(|_| None));
        let mut y = ui::HEADER_H + 6;
        for (slot, (index, state)) in self.rows.iter_mut().zip(view.indices.into_iter().zip(view.states)) {
            let Some((index, state)) = index.zip(state) else { continue; };
            if let Some(row) = take_row(&mut previous, index) {
                *slot = Some(row);
            } else if let Some(mut row) = take_row(&mut self.exiting, index) {
                row.opacity.to(255, Preset::Text, mode);
                row.set_hittable(b, true);
                *slot = Some(row);
            } else if let Some((name, _)) = cube_intake::watch_module(index) {
                let spec = InfoCardSpec { y, title: name, value: status(state) };
                if let Some(card) = chaos_ui::retained_info_card(b, self.content, spec, Some(choose))
                    .filter(|card| !card.info.surface.is_null())
                {
                    let awaiting_space = mode == Mode::Full;
                    let opacity = if awaiting_space { 0 } else { 255 };
                    let row = ListRow {
                        index, state, card, position: Track::at(y),
                        opacity: Track::at(opacity), awaiting_space,
                    };
                    if awaiting_space {
                        reflow::opacity(&row.card.info, opacity);
                        row.set_hittable(b, false);
                    }
                    *slot = Some(row);
                }
            }
            if let Some(row) = slot.as_mut() {
                if row.state != state && row.card.set_value(b, status(state)) {
                    row.state = state;
                }
                row.position.to(y, Preset::Layout, mode);
                row.card.place(b, row.position.value());
                y += row.card.occupied_height() + 8;
            }
        }
        for mut row in previous.into_iter().flatten() {
            if mode == Mode::Reduced || row.opacity.value() == 0 {
                row.delete();
                continue;
            }
            row.set_hittable(b, false);
            row.opacity.to(0, Preset::Text, mode);
            // At most one page of exits is retained even after repeated refreshes.
            let slot = self.exiting.iter().position(Option::is_none).unwrap_or(0);
            if let Some(row) = self.exiting[slot].replace(row) {
                row.delete();
            }
        }
        if view.indices[0].is_none() {
            if self.empty.is_null() {
                self.empty = chaos_ui::section_heading(b, self.content, y, "暂无可管理模块\0".as_bytes());
                if !self.empty.is_null() && self.exiting.iter().any(Option::is_some) {
                    (b.object_add_flag)(self.empty, chaos_ui::FLAG_HIDDEN);
                }
            }
        } else {
            delete_handle(&mut self.empty);
        }
        y += pager(b, self.content, &mut self.previous, y, mode, offset > 0, "上一页\0", previous_page);
        y += pager(b, self.content, &mut self.next, y, mode, view.has_next, "下一页\0", next_page);
        if self.spacer.object.is_null() {
            self.spacer = LayoutItem::at(chaos_ui::list_spacer(b, self.content, y, 12), y);
        } else {
            self.spacer.y.to(y, Preset::Layout, mode);
            self.spacer.draw(b, 0);
        }
        if mode == Mode::Reduced {
            self.advance_reflow(4_000);
        }
    }

    #[cfg(chaos_target_generated)]
    fn reflowing(&self) -> bool {
        self.rows.iter().flatten().any(|row| {
            row.position.moving() || row.opacity.moving() || row.awaiting_space
        }) || self.exiting.iter().any(Option::is_some)
            || self.previous.y.moving() || self.next.y.moving() || self.spacer.y.moving()
    }

    unsafe fn advance_reflow(&mut self, elapsed: u32) {
        let b = components::backend();
        for row in self.rows.iter_mut().flatten() {
            if row.position.advance(elapsed) {
                row.card.place(&b, row.position.value());
            }
        }
        for slot in &mut self.exiting {
            if let Some(row) = slot.as_mut() {
                row.advance_opacity(elapsed);
                if !row.opacity.moving() {
                    slot.take().unwrap().delete();
                }
            }
        }
        let bounds = self.rows.each_ref().map(|slot| slot.as_ref().map(|row| {
            let y = row.position.value();
            (y, y + row.card.occupied_height())
        }));
        for (index, slot) in self.rows.iter_mut().enumerate() {
            let Some(row) = slot.as_mut() else { continue; };
            if row.awaiting_space {
                let (top, bottom) = bounds[index].unwrap();
                let above = bounds[..index].iter().rev().flatten().next();
                let below = bounds[index + 1..].iter().flatten().next();
                if above.is_none_or(|&(_, end)| end <= top + 3)
                    && below.is_none_or(|&(start, _)| start >= bottom - 3)
                {
                    row.opacity.to(255, Preset::Text, Mode::Full);
                    row.awaiting_space = false;
                }
            }
            let was_visible = row.opacity.value() > 0;
            row.advance_opacity(elapsed);
            if !was_visible && row.opacity.value() > 0 {
                row.set_hittable(&b, true);
            }
        }
        if !self.empty.is_null() && self.exiting.iter().all(Option::is_none) {
            (b.object_clear_flag)(self.empty, chaos_ui::FLAG_HIDDEN);
        }
        self.previous.advance(&b, chaos_ui::THEME.card_x, elapsed);
        self.next.advance(&b, chaos_ui::THEME.card_x, elapsed);
        self.spacer.advance(&b, 0, elapsed);
    }
}

fn take_row(rows: &mut [Option<ListRow>; ROWS], index: usize) -> Option<ListRow> {
    rows.iter_mut().find(|slot| slot.as_ref().is_some_and(|row| row.index == index))?.take()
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
    item: &mut LayoutItem,
    y: i32,
    mode: Mode,
    available: bool,
    title: &str,
    action: unsafe extern "C" fn(*mut c_void),
) -> i32 {
    if !available {
        item.remove();
        return 0;
    }
    if item.object.is_null() {
        *item = LayoutItem::at(
            chaos_ui::action_card_with_height(b, content, y, 70, title.as_bytes(), Some(action)), y,
        );
    } else {
        item.y.to(y, Preset::Layout, mode);
        item.draw(b, chaos_ui::THEME.card_x);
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
    delete_handle(&mut details.entry);
    delete_handle(&mut details.remove);
    delete_handle(&mut details.spacer);
    if let Some(info) = details.info.take() {
        if !info.info.surface.is_null() { platform::lvx_object_delete(info.info.surface); }
    }
    let body = details.content;
    let top = details.info_y();
    let mut summary=[0;128];
    let spec = InfoCardSpec {
        y: top,
        title: name,
        value: detail_status(index,state,&mut summary),
    };
    let Some(info) = chaos_ui::retained_info_card(b, body, spec, None) else {
        return;
    };
    let mut y = top + info.occupied_height() + 8;
    details.info = Some(info);
    if crate::cube_runtime::active(index).is_some_and(|(module,_)|module.pages.is_some()) {
        details.entry = chaos_ui::action_card_with_background(b,body,y,106,"进入插件页面\0".as_bytes(),
            chaos_ui::THEME.accent,Some(enter));
        y+=114;
    }
    if state.can_remove() && details.toggle.is_some() {
        details.remove = chaos_ui::action_card_with_background(
            b,
            body,
            y,
            106,
            "删除模块\0".as_bytes(),
            chaos_ui::THEME.danger,
            Some(confirm),
        );
        y+=114;
    }
    details.spacer = chaos_ui::list_spacer(b, body, y, 12);
}

fn detail_status<'a>(index:usize,state:ModuleState,out:&'a mut [u8;128])->&'a [u8] {
    let label=match state {
        ModuleState::Active=>"启用\0".as_bytes(),
        ModuleState::Installed=>"未启用\0".as_bytes(),
        _=>status(state),
    };
    let version=cube_intake::module_version(index).unwrap_or(b"?\0");
    let mut offset=0;
    for part in [label," 版本号: ".as_bytes(),version] {
        let length=part.iter().position(|&b|b==0).unwrap_or(part.len());
        if offset+length>=out.len() {return status(state);}
        out[offset..offset+length].copy_from_slice(&part[..length]);offset+=length;
    }
    out[offset]=0;&out[..offset+1]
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
            list.rows.iter().flatten()
                .find(|row| row.card.info.surface == object && row.opacity.value() > 0)
                .map(|row| row.index)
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
