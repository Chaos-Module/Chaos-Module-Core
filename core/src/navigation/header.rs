//! The clock and Back target have one owner. Temporary, non-interactive
//! artwork uses the same bounded spring position as the two page bodies.
use super::{set_visible, Page};
use crate::{components, platform, ui};
use chaos_ui::{motion::ONE, page_scrim, ALIGN_TOP_LEFT};
use core::{ffi::c_void, ptr};

const MORE: &[u8] = concat!(env!("CHAOS_ASSET_DIR"), "/keyboard_more.bin\0").as_bytes();

#[derive(Clone, Copy)]
struct Blend {
    title: *mut c_void,
    old: *mut c_void,
    mask: *mut c_void,
    more: *mut c_void,
    more_mask: *mut c_void,
}

static mut BLEND: Option<Blend> = None;

unsafe fn area(parent: *mut c_void, x: i32, y: i32, w: i32, h: i32) -> *mut c_void {
    let b = components::backend();
    let layer = page_scrim(&b, parent);
    if !layer.is_null() {
        (b.object_set_size)(layer, w, h);
        (b.object_align)(layer, ALIGN_TOP_LEFT, x, y);
    }
    layer
}

pub(super) unsafe fn begin(lower: Page, upper: Page, fraction: i32) {
    finish();
    if lower.header.is_null() || upper.header.is_null() { return; }
    let home = lower.descriptor.is_null();
    // Both non-home pinned entry pages are titled 更多. Never retain a
    // pointer to a provider's title across a repaint.
    if !home && (*lower.descriptor).page_id != crate::core_pages::SETTINGS_ID { return; }
    let title = area(upper.header, 78, 35, 180, 45);
    if title.is_null() { return; }
    let old = if home {
        ui::add_image(title, ui::ASSET_HEADER, -78, -35)
    } else {
        chaos_ui::label(&components::backend(), title, chaos_ui::LabelSpec {
            text: "更多\0".as_bytes(), size: 32, centered: true, ..Default::default()
        })
    };
    let mask = area(title, 0, 0, 180, 45);
    if old.is_null() || mask.is_null() {
        platform::lvx_object_delete(title);
        return;
    }
    platform::lv_obj_clear_flag(old, chaos_ui::FLAG_CLICKABLE);
    let mut blend = Blend { title, old, mask, more: ptr::null_mut(), more_mask: ptr::null_mut() };
    if home {
        let more = area(upper.header, 258, 6, 72, 72);
        if !more.is_null() {
            platform::lv_obj_set_style_bg_opa(more, 0, 0);
            let art = ui::add_image(more, MORE, 0, 0);
            let cover = area(more, 0, 0, 72, 72);
            if !art.is_null() && !cover.is_null() {
                platform::lv_obj_clear_flag(art, chaos_ui::FLAG_CLICKABLE);
                platform::lv_obj_set_style_radius(cover, 36, 0);
                blend.more = more;
                blend.more_mask = cover;
            } else {
                platform::lvx_object_delete(more);
            }
        }
    }
    BLEND = Some(blend);
    paint(fraction);
}

pub(super) unsafe fn paint(fraction: i32) {
    let Some(blend) = BLEND else { return; };
    let t = fraction.clamp(0, ONE);
    // Replace the title only at full occlusion. No frame draws two strings.
    let first = t * 2 < ONE;
    set_visible(blend.old, first);
    platform::lv_obj_set_style_bg_opa(blend.title, if first { 255 } else { 0 }, 0);
    let shade = (t.min(ONE - t) * 510 / ONE) as u8;
    platform::lv_obj_set_style_bg_opa(blend.mask, shade, 0);
    if !blend.more.is_null() {
        platform::lv_obj_set_style_bg_opa(blend.more_mask, (t * 255 / ONE) as u8, 0);
    }
}

pub(super) unsafe fn finish() {
    if let Some(blend) = (*ptr::addr_of_mut!(BLEND)).take() {
        platform::lvx_object_delete(blend.title);
        if !blend.more.is_null() { platform::lvx_object_delete(blend.more); }
    }
}
