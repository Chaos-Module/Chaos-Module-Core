//! Home shell: module-owned registrations precede Core navigation. No business
//! widgets, titles, values or reserved image slots are built into this page.
use core::{ffi::c_void,ptr};
use crate::{components,cube_readouts,platform,ui};
static mut ROOT:*mut c_void=ptr::null_mut();
static mut CONTENT:*mut c_void=ptr::null_mut();
static mut CLOCK:*mut c_void=ptr::null_mut();
static mut TIMER:*mut c_void=ptr::null_mut();
static mut VISIBLE:bool=false;
static mut DIRTY:bool=true;

pub(crate) unsafe fn changed() {DIRTY=true;}
unsafe fn rebuild() {
    if !VISIBLE || ROOT.is_null() {return;}
    cube_readouts::unmount();
    if !CONTENT.is_null() {platform::lvx_object_delete(CONTENT);}
    let b=components::backend();
    CONTENT=chaos_ui::page_content(&b,ROOT);
    if CONTENT.is_null() {return;}
    platform::lv_obj_set_scroll_dir(CONTENT,platform::LV_DIR_VER);
    platform::lv_obj_set_scrollbar_mode(CONTENT,platform::LV_SCROLLBAR_MODE_OFF);
    let y=cube_readouts::mount(CONTENT);
    chaos_ui::section_heading(&b,CONTENT,y,"工具\0".as_bytes());
    components::route_action(CONTENT,y+50,106,"更多\0".as_bytes(),crate::core_pages::TOOLS_ID,crate::core_pages::open_tools);
    chaos_ui::list_spacer(&b,CONTENT,y+156,20);
    DIRTY=false;
}
pub(crate) unsafe fn repaint() {
    if !VISIBLE {return;}
    if DIRTY {rebuild();cube_readouts::refresh();}
}
unsafe extern "C" fn tick(_timer:*mut c_void) {
    if !VISIBLE {return;}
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
    ui::add_image(root,ui::ASSET_HEADER,0,0);
    let overlay=ui::overlay_backend();
    CLOCK=chaos_ui::page_header(&overlay,root,ui::back_clicked).clock;
    (overlay.hit_create)(root,258,6,72,72,crate::core_pages::open_settings);
    resume();
}
pub unsafe fn resume() {
    if ROOT.is_null() {return;}
    VISIBLE=true;
    if TIMER.is_null() {TIMER=platform::lv_timer_create(tick,1000,ptr::null_mut());}
    tick(ptr::null_mut());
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
    crate::motion::forget_tree(ROOT);
    pause();cube_readouts::unmount();
    ROOT=ptr::null_mut();CONTENT=ptr::null_mut();CLOCK=ptr::null_mut();DIRTY=true;
}
