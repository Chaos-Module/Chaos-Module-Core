//! Home shell: module-owned registrations precede Core navigation. No business
//! widgets, titles, values or reserved image slots are built into this page.
use crate::{components, cube_readouts, platform, ui};
use core::{ffi::c_void, ptr};
#[cfg(chaos_target_generated)]
mod initializing;
#[cfg(chaos_target_generated)]
mod shortcuts;
#[cfg(chaos_target_generated)]
static mut LOADING: Option<initializing::Page> = None;
static mut ROOT: *mut c_void = ptr::null_mut();
static mut BODY_ROOT: *mut c_void = ptr::null_mut();
static mut CONTENT: *mut c_void = ptr::null_mut();
static CLOCK_PAINT: ui::ClockPaint = ui::ClockPaint::new();
static mut CLOCK: *mut c_void = ptr::null_mut();
static mut TIMER: *mut c_void = ptr::null_mut();
static mut VISIBLE: bool = false;
static mut DIRTY: bool = true;
// Registration lasts for the lifetime of Core, unlike a page mount.
static mut ANNOUNCED: bool = false;
static mut NOTICE: *mut c_void = ptr::null_mut();
static mut NOTICE_TICKS: u8 = 0;
unsafe fn dismiss_notice() {
    let notice = NOTICE;
    NOTICE = ptr::null_mut();
    NOTICE_TICKS = 0;
    if !notice.is_null() { platform::lvx_object_delete(notice); }
}
#[cfg(chaos_target_generated)]
static mut GATED: bool = false;

#[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
pub(crate) unsafe fn settled() -> bool {
    VISIBLE && !DIRTY && !CONTENT.is_null()
}

pub(crate) unsafe fn changed() {
    DIRTY = true;
}

// Show the first frame before draining registrations. Background work, repeat
// launches and Little all keep their original dispatch behaviour.
#[cfg(chaos_target_generated)]
pub(crate) unsafe fn activation_budget() -> usize {
    if !VISIBLE || !GATED || !crate::cube_intake::initializing() {
        return usize::MAX;
    }
    if (*ptr::addr_of!(LOADING)).is_none() {
        0
    } else {
        2
    }
}

#[cfg(chaos_target_generated)]
unsafe extern "C" fn continue_home(event: *mut c_void) {
    if crate::core_pages::clicked(event)
        && (&*ptr::addr_of!(LOADING))
            .as_ref()
            .is_some_and(|page| page.can_continue)
    {
        // Retire the tree on the next UI poll, not from its own button.
        crate::cube_intake::finish_initialization();
    }
}

#[cfg(chaos_target_generated)]
unsafe fn replace_gate() {
    crate::agreement::reset();
    LOADING = None;
    CLOCK = ptr::null_mut();
    if !BODY_ROOT.is_null() {
        crate::motion::forget_tree(BODY_ROOT);
        platform::lvx_object_delete(BODY_ROOT);
    }
    BODY_ROOT = chaos_ui::page_surface(&components::backend(), ROOT);
}

#[cfg(chaos_target_generated)]
unsafe fn initializing() -> bool {
    use crate::cube_intake;
    if !cube_intake::initializing() {
        return false;
    }
    let Some(p) =
        cube_intake::initialization_progress(|i| crate::cube_runtime::active(i).is_some())
    else {
        return false;
    };
    if (*ptr::addr_of!(LOADING)).is_none() {
        replace_gate();
        LOADING = initializing::Page::mount(BODY_ROOT, continue_home);
    }
    if let Some(page) = (&mut *ptr::addr_of_mut!(LOADING)).as_mut() {
        let name = p
            .next
            .and_then(cube_intake::watch_module)
            .map_or(b"\0".as_slice(), |(name, _)| name);
        if !page.paint(p, name, platform::motion_milliseconds()) {
            return true;
        }
    }
    crate::cube_intake::finish_initialization();
    false
}
unsafe fn rebuild() {
    if !VISIBLE || BODY_ROOT.is_null() {
        return;
    }
    #[cfg(chaos_target_generated)]
    shortcuts::clear();
    cube_readouts::unmount();
    if !CONTENT.is_null() {
        platform::lvx_object_delete(CONTENT);
    }
    let b = components::backend();
    CONTENT = crate::core_pages::scrolling_body(BODY_ROOT);
    if CONTENT.is_null() {
        return;
    }
    #[cfg(chaos_target_generated)]
    let y = shortcuts::mount_readouts(CONTENT, ui::HEADER_H);
    #[cfg(not(chaos_target_generated))]
    let y = cube_readouts::mount(CONTENT, ui::HEADER_H);
    chaos_ui::section_heading(&b, CONTENT, y, "工具\0".as_bytes());
    let y = y + 50;
    #[cfg(chaos_target_generated)]
    let y = shortcuts::mount_tools(CONTENT, y);
    chaos_ui::action_card(
        &b,
        CONTENT,
        y,
        "更多\0".as_bytes(),
        Some(crate::core_pages::open_tools),
    );
    let bottom = y + 106;
    #[cfg(chaos_target_generated)]
    let bottom = crate::cube_pages::extension::home(CONTENT, bottom);
    chaos_ui::list_spacer(&b, CONTENT, bottom, 20);
    DIRTY = false;
    if !ANNOUNCED && !TIMER.is_null() && crate::app::registered() {
        NOTICE = chaos_ui::floating::chip(&b, ROOT, "Chaos 已注入\0".as_bytes(), 194, false);
        if !NOTICE.is_null() {
            (b.object_align)(NOTICE, chaos_ui::ALIGN_CENTER, 0, chaos_ui::THEME.screen_h / 4);
            ANNOUNCED = true;
            NOTICE_TICKS = 2;
        }
    }
}
pub(crate) unsafe fn repaint() {
    paint(true);
}

// A timer refresh samples after painting, so it must not also sample in
// rebuild. A standalone owner repaint still populates new cards immediately.
unsafe fn paint(sample_new: bool) {
    if !VISIBLE {
        return;
    }
    #[cfg(chaos_target_generated)]
    if GATED {
        if !crate::agreement::accepted() {
            crate::agreement::refresh();
            return;
        }
        if initializing() {
            return;
        }
        replace_gate();
        GATED = false;
        CLOCK_PAINT.reset();
        CLOCK = components::home_header(ROOT).clock;
    }
    #[cfg(chaos_target_generated)]
    if crate::cube_pages::extension::home_changed() {
        DIRTY = true;
    }
    if DIRTY {
        rebuild();
        if sample_new { cube_readouts::refresh(); }
    }
}
unsafe extern "C" fn tick(timer: *mut c_void) {
    if timer.is_null() || timer != TIMER || !VISIBLE {
        return;
    }
    if NOTICE_TICKS != 0 {
        NOTICE_TICKS -= 1;
        if NOTICE_TICKS == 0 { dismiss_notice(); }
    }
    // /proc sampling competes with motion on the UI thread. Defer only
    // periodic readouts, never initial paint, consent or startup progress.
    #[cfg(chaos_target_generated)]
    if !DIRTY && !GATED && crate::scroll_indicator::moving() {
        CLOCK_PAINT.refresh(CLOCK);
        return;
    }
    refresh();
}
unsafe fn refresh() {
    paint(false);
    CLOCK_PAINT.refresh(CLOCK);
    cube_readouts::refresh();
}
pub unsafe fn mount(root: *mut c_void) {
    if root.is_null() {
        return;
    }
    CLOCK_PAINT.reset();
    ROOT = root;
    CONTENT = ptr::null_mut();
    DIRTY = true;
    BODY_ROOT = chaos_ui::page_surface(&components::backend(), root);
    #[cfg(chaos_target_generated)]
    let consent = crate::agreement::accepted();
    #[cfg(chaos_target_generated)]
    if !consent || crate::cube_intake::initializing() {
        GATED = true;
        crate::agreement::reset();
        if !consent && !BODY_ROOT.is_null() {
            let list = crate::core_pages::scrolling_body(BODY_ROOT);
            CLOCK = components::titled_header(BODY_ROOT, crate::agreement::TITLE, ui::back_clicked)
                .clock;
            crate::agreement::render(list, true);
        }
        resume();
        return;
    }
    CLOCK = components::home_header(root).clock;
    resume();
}
pub unsafe fn resume() {
    resume_home(true);
}

#[cfg(chaos_target_generated)]
pub(crate) unsafe fn after_pop() {
    // The retained tree is already on screen. Keep /proc reads and module
    // callbacks out of the last frame. A changed owner must still be rebuilt.
    resume_home(false);
}

unsafe fn resume_home(immediate: bool) {
    if ROOT.is_null() {
        return;
    }
    VISIBLE = true;
    if TIMER.is_null() {
        TIMER = platform::lv_timer_create(tick, 1000, ptr::null_mut());
    }
    if immediate || TIMER.is_null() {
        refresh();
    } else {
        repaint();
    }
}
pub unsafe fn pause() {
    dismiss_notice();
    #[cfg(chaos_target_generated)]
    crate::motion::settle();
    VISIBLE = false;
    let timer = TIMER;
    TIMER = ptr::null_mut();
    if !timer.is_null() {
        platform::lv_timer_del(timer);
    }
}
pub unsafe fn unmount() {
    #[cfg(chaos_target_generated)]
    {
        crate::agreement::reset();
        LOADING = None;
        GATED = false;
    }
    #[cfg(chaos_target_generated)]
    crate::motion::forget_tree(ROOT);
    #[cfg(chaos_target_generated)]
    shortcuts::clear();
    pause();
    cube_readouts::unmount();
    ROOT = ptr::null_mut();
    BODY_ROOT = ptr::null_mut();
    CONTENT = ptr::null_mut();
    CLOCK = ptr::null_mut();
    DIRTY = true;
}
