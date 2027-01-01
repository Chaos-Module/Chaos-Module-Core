//! Actual target driver for shared native components; no business content.
use core::ffi::c_void;
use crate::platform;
#[cfg(not(any(chaos_lvgl8, chaos_p65)))]
use crate::generated_symbols::SYMBOLS;

// Only compile-time paths can be retained by native image widgets. The
// installer selects a profile slot once, before the launcher is published.
macro_rules! asset {
    ($($part:literal),+) => {{
        #[cfg(all(chaos_p65, feature = "cube-intake"))]
        if $crate::platform::watch_display::legacy_project() {
            concat!(env!("CHAOS_LEGACY_PROJECT"), "/", $($part,)+ "\0").as_bytes()
        } else {
            concat!(env!("CHAOS_ASSET_DIR"), "/", $($part,)+ "\0").as_bytes()
        }
        #[cfg(not(all(chaos_p65, feature = "cube-intake")))]
        concat!(env!("CHAOS_ASSET_DIR"), "/", $($part,)+ "\0").as_bytes()
    }};
}
pub(crate) use asset;

/// Call after creating the body and before drawing the fixed header controls.
pub(crate) unsafe fn header_backdrop(root: *mut c_void) {
    let b = backend();
    let backdrop = (b.object_create)(root);
    if backdrop.is_null() {
        return;
    }
    (b.object_flatten)(backdrop);
    (b.object_clear_flag)(backdrop, chaos_ui::FLAG_SCROLLABLE | chaos_ui::FLAG_CLICKABLE | chaos_ui::FLAG_EVENT_BUBBLE);
    (b.object_align)(backdrop, chaos_ui::ALIGN_TOP_LEFT, 0, 0);
    platform::lv_obj_set_style_bg_opa(backdrop, 0, 0);
    if !chaos_ui::scrolling_header_fade(
        &b, &image_backend(), backdrop, asset!("scrolling_header.bin").as_ptr().cast(),
    ) {
        platform::lvx_object_delete(backdrop);
    }
}

pub(crate) unsafe fn titled_header(
    root: *mut c_void,
    title: &[u8],
    on_back: unsafe extern "C" fn(*mut c_void),
) -> chaos_ui::PageHeader {
    header_backdrop(root);
    #[cfg(feature = "display-432x514")]
    {
        chaos_ui::watch_header(&backend(), &image_backend(), root, title,
            (asset!("nav_back.bin").as_ptr().cast(), on_back), None)
    }
    #[cfg(not(feature = "display-432x514"))]
    {
        crate::ui::add_image(root, asset!("nav_back.bin"), 6, 6);
        chaos_ui::titled_header(&backend(), &crate::ui::overlay_backend(), root, title, on_back)
    }
}

#[cfg(feature = "cube-intake")]
pub(crate) unsafe fn home_header(root: *mut c_void) -> chaos_ui::PageHeader {
    use crate::{core_pages::open_settings, ui};
    header_backdrop(root);
    #[cfg(feature = "display-432x514")]
    {
        chaos_ui::watch_header(&backend(), &image_backend(), root, b"Chaos\0",
            (asset!("nav_back.bin").as_ptr().cast(), ui::back_clicked),
            Some((asset!("keyboard_more.bin").as_ptr().cast(), open_settings)))
    }
    #[cfg(not(feature = "display-432x514"))]
    {
        ui::add_image(root, ui::ASSET_HEADER, 0, 0);
        let overlay = ui::overlay_backend();
        let header = chaos_ui::page_header(&overlay, root, ui::back_clicked);
        (overlay.hit_create)(root, ui::SCREEN_W - 78, 6, 72, 72, open_settings);
        header
    }
}

unsafe extern "C" fn create(parent:*mut c_void)->*mut c_void {
    let object = platform::object_create(parent);
    #[cfg(chaos_target_generated)]
    crate::motion::register(object, parent);
    object
}
unsafe extern "C" fn label(parent:*mut c_void)->*mut c_void { platform::lvx_label_create(parent) }
unsafe extern "C" fn text(object:*mut c_void,text:*const u8) { platform::lvx_label_set_text(object,text) }
unsafe extern "C" fn size(object:*mut c_void,w:i32,h:i32) { platform::lvx_object_set_size(object,w,h) }
unsafe extern "C" fn align(object:*mut c_void,a:u32,x:i32,y:i32) { platform::lvx_object_align(object,a,x,y) }
unsafe extern "C" fn add(object:*mut c_void,flags:u32) { platform::lvx_object_add_flag(object,flags) }
unsafe extern "C" fn clear(object:*mut c_void,flags:u32) { platform::lv_obj_clear_flag(object,flags) }
unsafe extern "C" fn flatten(object:*mut c_void) { platform::object_remove_styles(object) }
unsafe extern "C" fn background(object:*mut c_void,color:u32) {
    #[cfg(chaos_target_generated)]
    crate::motion::background(object, color);
    platform::lv_obj_set_style_bg_color(object,color,0);
    platform::lv_obj_set_style_bg_opa(object,255,0);
}
unsafe extern "C" fn radius(object:*mut c_void,r:i32) { platform::lv_obj_set_style_radius(object,r,0) }
unsafe extern "C" fn color(object:*mut c_void,c:u32) {
    platform::text_color(object,c);
    platform::text_opacity(object,255);
}
unsafe extern "C" fn font(object:*mut c_void,size:i32) {
    #[cfg(any(chaos_lvgl8, chaos_p65))]
    platform::lvx_style_apply(object, size as usize, 255, 0);
    #[cfg(not(any(chaos_lvgl8, chaos_p65)))]
    {
        let style = match size {
            20 => SYMBOLS.style_misans_medium_20,
            24 => SYMBOLS.style_misans_medium_24,
            #[cfg(chaos_p67_v4)]
            26 => SYMBOLS.style_misans_medium_26,
            #[cfg(not(chaos_p67_v4))]
            26 => SYMBOLS.style_misans_medium_24,
            28 => SYMBOLS.style_misans_medium_28,
            32 => SYMBOLS.style_misans_medium_32,
            #[cfg(chaos_p67_v4)]
            36 => SYMBOLS.style_misans_medium_36,
            #[cfg(not(chaos_p67_v4))]
            36 => SYMBOLS.style_misans_medium_40,
            40 => SYMBOLS.style_misans_medium_40,
            _ => return,
        };
        platform::lvx_style_apply(object,style,255,0);
    }
    platform::lv_obj_clear_flag(object,platform::LV_OBJ_FLAG_CLICKABLE|platform::LV_OBJ_FLAG_SCROLLABLE);
}
unsafe extern "C" fn click(object:*mut c_void,cb:unsafe extern "C" fn(*mut c_void)) {
    #[cfg(chaos_target_generated)]
    crate::motion::bind_press(object);
    platform::lv_obj_clear_flag(object,platform::LV_OBJ_FLAG_EVENT_BUBBLE);
    platform::lv_obj_add_event_cb(object,cb as *const () as *const c_void,7,core::ptr::null_mut());
}

pub const fn backend()->chaos_ui::Backend {
    chaos_ui::Backend { label_create:label,label_set_text:text,object_create:create,
        object_set_size:size,object_align:align,object_add_flag:add,object_clear_flag:clear,
        object_flatten:flatten,object_set_bg:background,object_set_radius:radius,
        label_set_color:color,label_set_font_size:font,object_on_click:click }
}

pub(crate) unsafe fn switch_to(switch: &mut chaos_ui::Switch, on: bool) {
    #[cfg(chaos_target_generated)]
    crate::motion::switch_to(switch, on, draw_switch);
    #[cfg(not(chaos_target_generated))]
    chaos_ui::switch_apply(&backend(), switch, on);
}

#[cfg(chaos_target_generated)]
unsafe fn draw_switch(visual: chaos_ui::SwitchVisual, fraction: i32) {
    visual.draw(&backend(), fraction);
}

#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub(crate) unsafe fn restore_switch(switch: &chaos_ui::Switch, position: i32) {
    crate::motion::switch_from(switch, position, draw_switch);
}

#[cfg(feature = "cube-intake")]
pub(crate) unsafe fn radio_to(visual: chaos_ui::RadioVisual, selected: bool) {
    #[cfg(chaos_target_generated)]
    crate::motion::radio_to(visual, selected, draw_radio);
    #[cfg(not(chaos_target_generated))]
    draw_radio(visual, if selected { chaos_ui::motion::ONE } else { 0 });
}

#[cfg(feature = "cube-intake")]
unsafe fn draw_radio(visual: chaos_ui::RadioVisual, fraction: i32) {
    visual.draw(&backend(), fraction, radio_opacity);
}

#[cfg(feature = "cube-intake")]
unsafe fn radio_opacity(object: *mut c_void, opacity: u8) {
    platform::lv_obj_set_style_bg_opa(object, opacity, 0);
}

/// A byte-range change is a content update within one reader. Keep the
/// title still and leave the incoming controls interactive from frame one.
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub(crate) unsafe fn refresh_content(surface: *mut c_void) {
    if crate::motion::reduced_motion() { return; }
    let scrim = chaos_ui::content_scrim(&backend(), surface);
    if !scrim.is_null() && !crate::motion::enter(scrim, 60, chaos_ui::motion::Preset::Text, draw_scrim) {
        platform::lvx_object_delete(scrim);
    }
}

#[cfg(all(feature = "cube-intake", chaos_target_generated))]
unsafe fn draw_scrim(scrim: *mut c_void, opacity: i32) {
    if opacity <= 0 {
        platform::lvx_object_delete(scrim);
    } else {
        platform::lv_obj_set_style_bg_opa(scrim, opacity.min(255) as u8, 0);
    }
}

unsafe extern "C" fn image(parent:*mut c_void,source:*const c_void)->*mut c_void {
    let object=platform::lv_image_create(parent);
    if !object.is_null() {
        platform::lv_image_set_src(object,source);
        platform::lv_obj_clear_flag(object,platform::LV_OBJ_FLAG_CLICKABLE|platform::LV_OBJ_FLAG_SCROLLABLE);
    }
    object
}
pub const fn image_backend()->chaos_ui::ImageBackend {chaos_ui::ImageBackend {create:image}}

unsafe extern "C" fn horizontal_scroll(object:*mut c_void) {
    platform::lv_obj_set_scroll_dir(object,3); // LV_DIR_HOR, verified LVGL enum.
    platform::lv_obj_set_scrollbar_mode(object,platform::LV_SCROLLBAR_MODE_OFF);
}
unsafe extern "C" fn get_x(object:*mut c_void)->i32 {platform::keyboard_scroll_x(object)}
unsafe extern "C" fn set_x(object:*mut c_void,x:i32) {platform::keyboard_scroll_to_x(object,x)}
unsafe fn key_feedback(key: *mut c_void, fill: *mut c_void) {
    #[cfg(chaos_target_generated)]
    crate::motion::bind_key_press(key, fill);
    #[cfg(not(chaos_target_generated))]
    let _ = (key, fill);
}
unsafe fn watch_scroll(object: *mut c_void) {
    #[cfg(chaos_target_generated)]
    platform::lv_obj_add_event_cb(object, crate::cube_pages::keyboard_scroll_changed as *const () as *const c_void,
        platform::LIST_INDICATOR_EVENTS.0, core::ptr::null_mut());
    #[cfg(not(chaos_target_generated))]
    let _ = object;
}

pub const fn keyboard_backend()->chaos_ui::KeyboardBackend {
    chaos_ui::KeyboardBackend { horizontal_scroll, get_x, set_x, key_feedback, watch_scroll }
}
