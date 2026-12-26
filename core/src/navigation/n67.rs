// SPDX-License-Identifier: Apache-2.0
//! Decorations are children of the Chaos activity only. They never refer to
//! module code and never acquire input outside the owner's page tree.
use super::*;
use crate::cube_runtime::n67::{value, DOT, TOUCH};

static mut BUTTON: *mut c_void = ptr::null_mut();
static mut MARK: *mut c_void = ptr::null_mut();

unsafe fn circle(size: i32, color: u32) -> *mut c_void {
    let obj = platform::lvx_page_content_create(ROOT);
    if !obj.is_null() {
        platform::lv_obj_clear_flag(
            obj,
            platform::LV_OBJ_FLAG_SCROLLABLE
                | platform::LV_OBJ_FLAG_CLICKABLE
                | platform::LV_OBJ_FLAG_EVENT_BUBBLE,
        );
        platform::lvx_object_add_flag(obj, platform::LV_OBJ_FLAG_FLOATING);
        platform::lvx_object_set_size(obj, size, size);
        platform::lv_obj_set_style_radius(obj, size / 2, 0);
        platform::lv_obj_set_style_bg_color(obj, color, 0);
        platform::lv_obj_set_style_bg_opa(obj, 195, 0);
    }
    obj
}
unsafe fn remove(slot: *mut *mut c_void) {
    let old = slot.replace(ptr::null_mut());
    if !old.is_null() {
        platform::lvx_object_delete(old);
    }
}
pub(super) unsafe fn clear() {
    remove(ptr::addr_of_mut!(BUTTON));
    remove(ptr::addr_of_mut!(MARK));
}
unsafe fn home() -> bool {
    !ROOT.is_null()
        && !PAUSED
        && DEPTH == 0
        && matches!(TRANSITION, None)
        && matches!(PENDING, None)
        && crate::agreement::accepted()
}
unsafe extern "C" fn shortcut(e: *mut c_void) {
    if !home() || !crate::core_pages::clicked(e) {
        return;
    }
    match value(DOT) {
        1 => {
            open(crate::core_pages::TOOLS_ID);
        }
        2 => {
            open(crate::core_pages::SETTINGS_ID);
        }
        _ => {}
    }
}
pub(crate) unsafe fn refresh_dot() {
    if value(TOUCH) == 0 {
        remove(ptr::addr_of_mut!(MARK));
    }
    if value(DOT) == 0 || !home() {
        remove(ptr::addr_of_mut!(BUTTON));
    } else if BUTTON.is_null() {
        BUTTON = circle(42, 0x247af4);
        if BUTTON.is_null() {
            return;
        }
        platform::lvx_object_align(BUTTON, platform::LV_ALIGN_TOP_LEFT, 288, 218);
        platform::lvx_object_add_flag(BUTTON, platform::LV_OBJ_FLAG_CLICKABLE);
        platform::lv_obj_add_event_cb(
            BUTTON,
            shortcut as *const () as *const c_void,
            7,
            ptr::null_mut(),
        );
    }
}
pub(super) unsafe fn touch(event: *mut c_void) {
    if ROOT.is_null() || PAUSED || event.is_null() || value(TOUCH) == 0 {
        return;
    }
    match platform::lv_event_get_code(event) {
        1 | 2 if crate::agreement::accepted() => {
            let Some((x, y)) = platform::touch_point(event) else {
                return;
            };
            if x >= 336 || y >= 480 {
                return;
            }
            let size = if value(TOUCH) == 1 { 12 } else { 22 };
            if MARK.is_null() {
                MARK = circle(size, 0x54e7fb);
            }
            if !MARK.is_null() {
                platform::lvx_object_align(
                    MARK,
                    platform::LV_ALIGN_TOP_LEFT,
                    x - size / 2,
                    y - size / 2,
                );
            }
        }
        3 | 8 => remove(ptr::addr_of_mut!(MARK)),
        _ => {}
    }
}
