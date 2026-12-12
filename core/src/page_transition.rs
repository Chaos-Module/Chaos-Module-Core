//! Keep both surfaces alive during navigation or pagination.
use crate::{components, platform};
use chaos_ui::{motion::{Mode, Preset, Spring, ONE}, CardAnchor, CardTransition, PagePush, THEME};
use core::{ffi::c_void, ptr};

#[derive(Clone, Copy)]
pub(crate) struct Layers {
    pub background: *mut c_void,
    pub foreground: *mut c_void,
    /// The incoming lower page is newer when a Cube view pops. Clip its
    /// viewport to the exposed left area so the outgoing page stays above it.
    pub clip: *mut c_void,
    pub pagination: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct ContentLayer {
    pub clip: *mut c_void,
    canvas: *mut c_void,
}

impl ContentLayer {
    pub(crate) unsafe fn create(surface: *mut c_void) -> Option<Self> {
        let backend = components::backend();
        let clip = chaos_ui::content_scrim(&backend, surface);
        if clip.is_null() { return None; }
        platform::lv_obj_set_style_bg_opa(clip, 0, 0);
        let canvas = chaos_ui::page_surface(&backend, clip);
        if canvas.is_null() {
            platform::lvx_object_delete(clip);
            return None;
        }
        (backend.object_set_size)(canvas, THEME.screen_w, THEME.screen_h - THEME.header_h);
        Some(Self { clip, canvas })
    }

    pub(crate) unsafe fn list(self) -> *mut c_void {
        let list = crate::core_pages::body(self.canvas);
        if !list.is_null() {
            platform::lvx_object_align(list, chaos_ui::ALIGN_TOP_LEFT, 0, 0);
        }
        list
    }

    pub(crate) fn pair(self, incoming: Self, forward: bool, pagination: bool) -> Layers {
        if forward {
            Layers { background: self.canvas, foreground: incoming.canvas,
                clip: ptr::null_mut(), pagination }
        } else {
            Layers { background: incoming.canvas, foreground: self.canvas,
                clip: incoming.clip, pagination }
        }
    }
}

pub(crate) struct PageTransition {
    pub timer: *mut c_void,
    spring: Spring,
    layers: Layers,
    shade: *mut c_void,
    module: Option<ModuleDrawing>,
    last_ms: Option<u32>,
}

#[derive(Clone, Copy)]
pub(crate) struct ModuleSource {
    pub surface: *mut c_void,
    pub title: *mut c_void,
    pub anchor: CardAnchor,
}

impl ModuleSource {
    unsafe fn show(self, show: bool) {
        let opacity = if show { 255 } else { 0 };
        platform::lv_obj_set_style_bg_opa(self.surface, opacity, 0);
        platform::text_opacity(self.title, opacity);
    }
}

struct ModuleDrawing {
    visual: CardTransition,
    source: ModuleSource,
}

impl PageTransition {
    pub(crate) unsafe fn begin(background: *mut c_void, foreground: *mut c_void,
        forward: bool, tick: platform::LvTimerCb) -> Option<Self>
    {
        let layers = Layers { background, foreground, clip: ptr::null_mut(), pagination: false };
        Self::with_layers(layers, forward, None, tick)
    }

    pub(crate) unsafe fn with_layers(layers: Layers, forward: bool,
        interrupted: Option<Spring>, tick: platform::LvTimerCb) -> Option<Self>
    {
        if crate::motion::reduced_motion() { return None; }
        let shade = if layers.pagination { ptr::null_mut() } else {
            let shade = chaos_ui::page_scrim(&components::backend(), layers.background);
            if shade.is_null() { return None; }
            shade
        };
        Self::start(layers, shade, None, forward, interrupted, tick)
    }

    pub(crate) unsafe fn module_entry(root: *mut c_void, background: *mut c_void, foreground: *mut c_void,
        source: ModuleSource, forward: bool, tick: platform::LvTimerCb) -> Option<Self>
    {
        if crate::motion::reduced_motion() { return None; }
        let b = components::backend();
        let visual = CardTransition::action(&b, root, "进入模块\0".as_bytes(), source.anchor.height);
        if visual.card.is_null() {
            if !visual.overlay.is_null() { platform::lvx_object_delete(visual.overlay); }
            return None;
        }
        let layers = Layers { background, foreground, clip: ptr::null_mut(), pagination: false };
        Self::start(layers, visual.overlay, Some(ModuleDrawing { visual, source }), forward, None, tick)
    }

    unsafe fn start(layers: Layers, shade: *mut c_void, module: Option<ModuleDrawing>, forward: bool,
        interrupted: Option<Spring>, tick: platform::LvTimerCb) -> Option<Self>
    {
        let timer = platform::lv_timer_create(tick, 16, core::ptr::null_mut());
        if timer.is_null() {
            if !shade.is_null() { platform::lvx_object_delete(shade); }
            return None;
        }
        let spring = interrupted.unwrap_or_else(|| Spring::new(if forward { 0 } else { ONE }));
        if let Some(module) = module.as_ref() { module.source.show(false); }
        let mut transition = Self { timer, spring, layers, shade, module,
            last_ms: platform::motion_milliseconds() };
        transition.retarget(forward);
        transition.paint();
        Some(transition)
    }

    pub(crate) fn going_forward(&self) -> bool {
        self.spring.target() == ONE
    }

    pub(crate) fn redirect(&mut self, forward: bool) {
        if self.going_forward() == forward { return; }
        self.retarget(forward);
    }

    pub(crate) fn spring(&self) -> Spring { self.spring }

    fn retarget(&mut self, forward: bool) {
        // Keep the displayed position. Drop only the velocity pointing away
        // from the new destination so the next frame responds to the input.
        let velocity = self.spring.velocity();
        if (forward && velocity < 0) || (!forward && velocity > 0) {
            self.spring.follow(self.spring.value(), 0);
        }
        let preset = if self.layers.pagination { Preset::Layout } else { Preset::Navigation };
        self.spring.retarget(if forward { ONE } else { 0 }, preset, Mode::Full);
    }

    pub(crate) unsafe fn advance(&mut self) -> bool {
        let now = platform::motion_milliseconds();
        let elapsed = match (now, self.last_ms) {
            (Some(now), Some(last)) => now.wrapping_sub(last),
            _ => 16,
        };
        self.last_ms = now;
        let position = self.spring.advance(elapsed);
        let near_end = (position - self.spring.target()).abs() <= ONE / 64
            && self.spring.velocity().abs() <= i64::from(ONE / 2);
        if near_end || crate::motion::reduced_motion() {
            return true;
        }
        self.paint();
        false
    }

    unsafe fn paint(&self) {
        if let Some(module) = self.module.as_ref() {
            self.paint_module(module);
            return;
        }
        let frame = if self.layers.pagination { PagePush::pagination(self.spring.value()) }
            else { PagePush::at(self.spring.value()) };
        let b = components::backend();
        PagePush::place(&b, self.layers.background, frame.background_x);
        PagePush::place(&b, self.layers.foreground, frame.foreground_x);
        if !self.layers.clip.is_null() {
            (b.object_set_size)(self.layers.clip, frame.foreground_x.max(1), THEME.screen_h - THEME.header_h);
        }
        if !self.shade.is_null() { platform::lv_obj_set_style_bg_opa(self.shade, frame.shade, 0); }
    }

    unsafe fn paint_module(&self, module: &ModuleDrawing) {
        let fraction = self.spring.value().clamp(0, ONE);
        let handoff = ONE / 2;
        if fraction < handoff {
            platform::lv_obj_clear_flag(self.layers.background, chaos_ui::FLAG_HIDDEN);
            platform::lvx_object_add_flag(self.layers.foreground, chaos_ui::FLAG_HIDDEN);
        } else {
            platform::lvx_object_add_flag(self.layers.background, chaos_ui::FLAG_HIDDEN);
            platform::lv_obj_clear_flag(self.layers.foreground, chaos_ui::FLAG_HIDDEN);
        }
        let target = CardAnchor { y: 6, height: 106 };
        let shade = module.visual.draw(&components::backend(), module.source.anchor, target, fraction);
        platform::lv_obj_set_style_bg_opa(self.shade, shade, 0);
        let opacity = (255 * (3 * (ONE - fraction)).min(ONE) / ONE) as u8;
        platform::lv_obj_set_style_bg_opa(module.visual.card, opacity, 0);
        if !module.visual.title.is_null() {
            // The destination uses its own labels. Clear the proxy title
            // before revealing them and fade it back when returning.
            let fade_window = ONE / 4;
            let title_opacity = 255 * (handoff - fraction).clamp(0, fade_window) / fade_window;
            platform::text_opacity(module.visual.title, title_opacity as u8);
        }
    }

    pub(crate) unsafe fn finish(self) {
        if let Some(module) = self.module.as_ref() { module.source.show(true); }
        let b = components::backend();
        PagePush::place(&b, self.layers.background, 0);
        PagePush::place(&b, self.layers.foreground, 0);
        if !self.layers.clip.is_null() {
            (b.object_set_size)(self.layers.clip, THEME.screen_w, THEME.screen_h - THEME.header_h);
        }
        platform::lv_timer_del(self.timer);
        if !self.shade.is_null() { platform::lvx_object_delete(self.shade); }
    }
}
