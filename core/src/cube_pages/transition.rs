//! Keep the preceding Cube render alive only for the visible page push.
use super::{platform, IMAGE, SURFACE, VIEWPORT};
use core::{ffi::c_void, ptr};

pub(super) struct Previous {
    viewport: *mut c_void,
    inner: *mut c_void,
    image: Option<platform::file_image::Image>,
}

impl Previous {
    pub(super) unsafe fn take() -> Self {
        Self {
            viewport: ptr::replace(ptr::addr_of_mut!(VIEWPORT), ptr::null_mut()),
            inner: ptr::replace(ptr::addr_of_mut!(SURFACE), ptr::null_mut()),
            image: (*ptr::addr_of_mut!(IMAGE)).take(),
        }
    }

    pub(super) fn discard(&mut self) {
        if !self.viewport.is_null() {
            unsafe { platform::lvx_object_delete(self.viewport); }
            self.viewport = ptr::null_mut();
        }
        self.image = None;
    }
}

impl Drop for Previous {
    fn drop(&mut self) { self.discard(); }
}

#[cfg(chaos_target_generated)]
pub(super) use animation::{finish, finish_for, old_target, start};

#[cfg(chaos_target_generated)]
mod animation {
    use super::*;
    use crate::page_transition::{Layer, PageTransition};
    use chaos_ui::motion::Spring;

    struct Slide {
        old: Previous,
        previous_route: super::super::Route,
        forward: bool,
        motion: PageTransition,
    }

    static mut SLIDE: Option<Slide> = None;

    pub(crate) unsafe fn start(old: Previous, previous_route: super::super::Route, forward: bool,
        interrupted: Option<(bool, Spring)>) {
        if old.inner.is_null() || old.viewport.is_null() { return; }
        let previous = Layer { viewport: old.viewport, surface: old.inner };
        let current = Layer { viewport: VIEWPORT, surface: SURFACE };
        let (background, foreground) = if forward { (previous, current) } else { (current, previous) };
        let spring = interrupted.filter(|(was_forward, _)| *was_forward != forward)
            .map(|(_, spring)| spring);
        let Some(motion) = PageTransition::begin(background, foreground, !forward,
            PageTransition::spring(forward, spring), tick) else { return; };
        SLIDE = Some(Slide { old, previous_route, forward, motion });
    }

    pub(crate) unsafe fn old_target(object: *mut c_void) -> bool {
        (&*ptr::addr_of!(SLIDE)).as_ref()
            .is_some_and(|slide| crate::motion::in_tree(object, slide.old.viewport))
    }

    unsafe extern "C" fn tick(timer: *mut c_void) {
        let Some(slide) = (&mut *ptr::addr_of_mut!(SLIDE)).as_mut() else { return; };
        if timer == slide.motion.timer && slide.motion.advance() { finish(); }
    }

    pub(crate) unsafe fn finish() {
        if let Some(slide) = (*ptr::addr_of_mut!(SLIDE)).take() { slide.motion.finish(); }
    }

    pub(crate) unsafe fn finish_for(route: super::super::Route) -> Option<(bool, Spring)> {
        let previous = (&*ptr::addr_of!(SLIDE)).as_ref()
            .filter(|slide| slide.previous_route == route)
            .map(|slide| (slide.forward, slide.motion.spring));
        finish();
        previous
    }
}
