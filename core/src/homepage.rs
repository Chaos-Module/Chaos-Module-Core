//! Home shell: module-owned registrations precede Core navigation. No business
//! widgets, titles, values or reserved image slots are built into this page.
use core::{ffi::c_void,ptr};
use crate::{components,cube_readouts,platform,ui};
#[cfg(chaos_target_generated)]
mod shortcuts;
static mut ROOT:*mut c_void=ptr::null_mut();
static mut BODY_ROOT:*mut c_void=ptr::null_mut();
static mut CONTENT:*mut c_void=ptr::null_mut();
static mut CLOCK:*mut c_void=ptr::null_mut();
static mut TIMER:*mut c_void=ptr::null_mut();
static mut VISIBLE:bool=false;
static mut DIRTY:bool=true;
#[cfg(chaos_target_generated)]
static mut GATED:bool=false;

#[cfg(any(chaos_application_service, chaos_p65))]
pub(crate) unsafe fn settled() -> bool {
    VISIBLE && !DIRTY && !CONTENT.is_null()
}

pub(crate) unsafe fn changed() {DIRTY=true;}
unsafe fn rebuild() {
    if !VISIBLE || BODY_ROOT.is_null() {return;}
    #[cfg(chaos_target_generated)]
    shortcuts::clear();
    cube_readouts::unmount();
    if !CONTENT.is_null() {platform::lvx_object_delete(CONTENT);}
    let b=components::backend();
    CONTENT=crate::core_pages::scrolling_body(BODY_ROOT);
    if CONTENT.is_null() {return;}
    #[cfg(chaos_target_generated)]
    let y=shortcuts::mount_readouts(CONTENT,ui::HEADER_H);
    #[cfg(not(chaos_target_generated))]
    let y=cube_readouts::mount(CONTENT, ui::HEADER_H);
    chaos_ui::section_heading(&b,CONTENT,y,"工具\0".as_bytes());
    let y=y+50;
    #[cfg(chaos_target_generated)]
    let y=shortcuts::mount_tools(CONTENT,y);
    chaos_ui::action_card(&b,CONTENT,y,"更多\0".as_bytes(),Some(crate::core_pages::open_tools));
    let bottom=y+106;
    #[cfg(chaos_target_generated)]
    let bottom=crate::cube_pages::extension::home(CONTENT,bottom);
    chaos_ui::list_spacer(&b,CONTENT,bottom,20);
    DIRTY=false;
}
pub(crate) unsafe fn repaint() {
    if !VISIBLE {return;}
    #[cfg(chaos_target_generated)]
    if GATED {
        if !crate::agreement::accepted() {
            crate::agreement::refresh();
            return;
        }
        // Called on the UI tick after the click has returned.
        crate::agreement::reset();
        crate::motion::forget_tree(BODY_ROOT);
        if !BODY_ROOT.is_null() {platform::lvx_object_delete(BODY_ROOT);}
        GATED=false;
        BODY_ROOT=chaos_ui::page_surface(&components::backend(),ROOT);
        CLOCK=components::home_header(ROOT).clock;
    }
    #[cfg(chaos_target_generated)]
    if crate::cube_pages::extension::home_changed() {DIRTY=true;}
    if DIRTY {rebuild();cube_readouts::refresh();}
}
unsafe extern "C" fn tick(timer:*mut c_void) {
    if timer.is_null() || timer != TIMER || !VISIBLE {return;}
    refresh();
}
unsafe fn refresh() {
    repaint();
    if !CLOCK.is_null() {
        let mut text=*b"--:--\0";ui::format_clock(&mut text);
        platform::lvx_label_set_text(CLOCK,text.as_ptr());
    }
    cube_readouts::refresh();
}
pub unsafe fn mount(root:*mut c_void) {
    if root.is_null() {return;}
    ROOT=root;CONTENT=ptr::null_mut();DIRTY=true;
    BODY_ROOT=chaos_ui::page_surface(&components::backend(),root);
    #[cfg(chaos_target_generated)]
    if !crate::agreement::accepted() {
        GATED=true;
        crate::agreement::reset();
        if !BODY_ROOT.is_null() {
            let list=crate::core_pages::scrolling_body(BODY_ROOT);
            CLOCK=components::titled_header(BODY_ROOT,crate::agreement::TITLE,ui::back_clicked).clock;
            crate::agreement::render(list,true);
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
    if ROOT.is_null() {return;}
    VISIBLE=true;
    if TIMER.is_null() {TIMER=platform::lv_timer_create(tick,1000,ptr::null_mut());}
    if immediate || TIMER.is_null() { refresh(); } else { repaint(); }
}
pub unsafe fn pause() {
    #[cfg(chaos_target_generated)]
    crate::motion::settle();
    VISIBLE=false;
    let timer=TIMER;TIMER=ptr::null_mut();
    if !timer.is_null() {platform::lv_timer_del(timer);}
}
pub unsafe fn unmount() {
    #[cfg(chaos_target_generated)]
    { crate::agreement::reset(); GATED=false; }
    #[cfg(chaos_target_generated)]
    crate::motion::forget_tree(ROOT);
    #[cfg(chaos_target_generated)]
    shortcuts::clear();
    pause();cube_readouts::unmount();
    ROOT=ptr::null_mut();BODY_ROOT=ptr::null_mut();CONTENT=ptr::null_mut();CLOCK=ptr::null_mut();DIRTY=true;
}
