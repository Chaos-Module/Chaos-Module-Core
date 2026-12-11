//! Animate the content beneath the Cube header. Retained image data lives
//! until the widget tree no longer draws it.
use super::{components, platform, ListIdentity, Route, IMAGE, SURFACE};
use crate::page_transition::{Layers, PageTransition};
use chaos_ui::{motion::Spring, THEME};
use core::{ffi::c_void, ptr};

#[derive(Clone, Copy)]
pub(super) struct Body {
    pub clip: *mut c_void,
    canvas: *mut c_void,
}

impl Body {
    pub(super) unsafe fn create(surface: *mut c_void) -> Option<Self> {
        let backend = components::backend();
        let clip = chaos_ui::content_scrim(&backend, surface);
        if clip.is_null() { return None; }
        platform::lv_obj_set_style_bg_opa(clip, 0, 0);
        let canvas = chaos_ui::page_surface(&backend, clip);
        if canvas.is_null() { return None; }
        (backend.object_set_size)(canvas, THEME.screen_w, THEME.screen_h - THEME.header_h);
        Some(Self { clip, canvas })
    }

    pub(super) unsafe fn list(self) -> *mut c_void {
        let list = crate::core_pages::body(self.canvas);
        if !list.is_null() {
            platform::lvx_object_align(list, chaos_ui::ALIGN_TOP_LEFT, 0, 0);
        }
        list
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Key {
    pub route: Route,
    pub list: Option<ListIdentity>,
}

pub(super) struct Retired {
    surface: *mut c_void,
    image: Option<platform::file_image::Image>,
}

impl Retired {
    pub(super) unsafe fn take() -> Self {
        Self { surface: ptr::replace(ptr::addr_of_mut!(SURFACE), ptr::null_mut()),
            image: (*ptr::addr_of_mut!(IMAGE)).take() }
    }

    pub(super) fn discard(&mut self) {
        if !self.surface.is_null() {
            unsafe { platform::lvx_object_delete(self.surface); }
            self.surface = ptr::null_mut();
        }
        self.image = None;
    }
}

impl Drop for Retired {
    fn drop(&mut self) { self.discard(); }
}

pub(super) struct Interrupted {
    previous: Key,
    forward: bool,
    pagination: bool,
    spring: Spring,
}

struct Slide {
    previous: Key,
    forward: bool,
    pagination: bool,
    retired: Retired,
    motion: PageTransition,
}

static mut SLIDE: Option<Slide> = None;

pub(super) unsafe fn start(old: Retired, previous: Key, target: Key, outgoing: Body, incoming: Body,
    forward: bool, pagination: bool, interrupted: Option<Interrupted>)
{
    let layers = if forward {
        Layers { background: outgoing.canvas, foreground: incoming.canvas,
            clip: ptr::null_mut(), pagination }
    } else {
        Layers { background: incoming.canvas, foreground: outgoing.canvas,
            clip: incoming.clip, pagination }
    };
    let spring = interrupted.filter(|slide| slide.previous == target
        && slide.forward != forward && slide.pagination == pagination).map(|slide| slide.spring);
    if let Some(motion) = PageTransition::with_layers(layers, forward, spring, tick) {
        platform::lv_obj_set_style_bg_opa(SURFACE, 0, 0);
        SLIDE = Some(Slide { previous, forward, pagination, retired: old, motion });
    }
}

pub(super) unsafe fn active() -> bool {
    (&*ptr::addr_of!(SLIDE)).is_some()
}

unsafe extern "C" fn tick(timer: *mut c_void) {
    let Some(slide) = (&mut *ptr::addr_of_mut!(SLIDE)).as_mut() else { return; };
    if timer == slide.motion.timer && slide.motion.advance() { finish(); }
}

pub(super) unsafe fn finish() -> Option<Interrupted> {
    let slide = (*ptr::addr_of_mut!(SLIDE)).take()?;
    let spring = slide.motion.spring();
    slide.motion.finish();
    platform::lv_obj_set_style_bg_opa(SURFACE, 255, 0);
    drop(slide.retired);
    Some(Interrupted { previous: slide.previous, forward: slide.forward,
        pagination: slide.pagination, spring })
}
