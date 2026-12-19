//! Animate a Cube page or its content. Retained image data lives
//! until the widget tree no longer draws it.
use super::{platform, ListIdentity, Route, IMAGE, PAGE_LAYER, SURFACE};
use crate::page_transition::{Layers, PageTransition};
pub(super) use crate::page_transition::PageLayer as Body;
use chaos_ui::motion::Spring;
use core::{ffi::c_void, ptr};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Key {
    pub route: Route,
    pub list: Option<ListIdentity>,
}

pub(super) struct Retired {
    layer: Option<Body>,
    preparing: Option<u32>,
    image: Option<platform::file_image::Image>,
}

impl Retired {
    pub(super) unsafe fn take() -> Self {
        SURFACE = ptr::null_mut();
        let layer = (*ptr::addr_of_mut!(PAGE_LAYER)).take();
        let preparing = if layer.is_some() { PageTransition::preparing() } else { None };
        Self { layer, preparing,
            image: (*ptr::addr_of_mut!(IMAGE)).take() }
    }

    pub(super) fn discard(&mut self) {
        if let Some(layer) = self.layer.take() {
            unsafe { layer.delete(); }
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
    body_only: bool,
    spring: Spring,
}

struct Slide {
    previous: Key,
    forward: bool,
    body_only: bool,
    retired: Retired,
    motion: PageTransition,
}

static mut SLIDE: Option<Slide> = None;

pub(super) unsafe fn start_page(old: Retired, previous: Key, target: Key,
    forward: bool, interrupted: Option<Interrupted>)
{
    let (Some(outgoing), Some(incoming)) = (old.layer, PAGE_LAYER) else { return; };
    start(old, previous, target, outgoing.pair(incoming, forward), forward, interrupted, false);
}

pub(super) unsafe fn start_body(old: Retired, previous: Key, target: Key, outgoing: Body, incoming: Body,
    forward: bool, interrupted: Option<Interrupted>)
{
    start(old, previous, target, outgoing.pair(incoming, forward), forward, interrupted, true);
}

unsafe fn start(old: Retired, previous: Key, target: Key, layers: Layers, forward: bool,
    interrupted: Option<Interrupted>, body_only: bool)
{
    let spring = interrupted.filter(|slide| slide.previous == target
        && slide.forward != forward && slide.body_only == body_only).map(|slide| slide.spring);
    if let Some(motion) = PageTransition::with_layers(layers, forward, spring, old.preparing, tick) {
        if body_only { platform::lv_obj_set_style_bg_opa(SURFACE, 0, 0); }
        SLIDE = Some(Slide { previous, forward, body_only, retired: old, motion });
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
    slide.motion.finish_removing_outgoing();
    if slide.body_only { platform::lv_obj_set_style_bg_opa(SURFACE, 255, 0); }
    drop(slide.retired);
    Some(Interrupted { previous: slide.previous, forward: slide.forward, body_only: slide.body_only,
        spring })
}
