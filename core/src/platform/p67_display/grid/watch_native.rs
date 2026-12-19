// SPDX-License-Identifier: Apache-2.0
//! P65 .031 has no per-icon geometry block. Its registered native layout
//! reads position and size from LVGL styles, including during editor exit.
use super::*;
use crate::platform::watch_display as display;

pub(crate) unsafe fn launcher() -> u32 {
    display::retained_grid()
}

pub(crate) unsafe fn curves_ready(grid: u32) -> bool {
    grid != 0 && matches_grid(grid) && supported(grid) && !animating(grid) && display::frame_idle()
}

unsafe fn animating(grid: u32) -> bool {
    // Native C7EECEC sets bit 2 during the axis animation. C7EE374
    // clears it. The adjacent halfword is gesture state, not a counter.
    ((grid + 0xaf2) as *const u8).read_volatile() & 4 != 0
}

pub(super) unsafe fn restore_layout(grid: u32) {
    let layout: unsafe extern "C" fn(u32, i32, u32) = transmute(SYMBOLS.launcher_grid_refresh);
    layout(grid, 0, 0);
}

pub(crate) unsafe fn refresh_native(grid: u32) -> bool {
    if launcher() != grid
        || !curves_ready(grid)
        || word(grid, 0) != SYMBOLS.launcher_grid_class as u32
    {
        return false;
    }
    restore_layout(grid);
    true
}

pub(crate) unsafe fn stop_return_animations(grid: u32, icons: &[u32]) {
    let del: unsafe extern "C" fn(u32, u32) -> u32 = transmute(SYMBOLS.animation_delete);
    if !animating(grid) {
        for &icon in icons {
            del(icon, 0);
        }
    }
}

pub(crate) unsafe fn begin_frame(_grid: u32, _icons: &[u32]) {
    hide_button();
}

pub(crate) unsafe fn place(icon: u32, frame: Frame) -> bool {
    if !frame.valid()
        || !display::data_range(icon as usize, 96)
        || word(icon, 0) != SYMBOLS.home_img_class as u32
        || parent(icon) != OWNER
    {
        return false;
    }
    if frame.visible == 0 {
        if word(icon, 0x2c) & 1 == 0 {
            obj_add_flag(icon, 1);
        }
        return true;
    }
    let (w, h) = (word(icon, 0x40), word(icon, 0x44));
    if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
        return false;
    }
    let zoom = (frame.diameter as u32 * 256).div_ceil(w).clamp(1, 512);
    let (width, height) = (
        ((w * zoom) >> 8).max(1) as i32,
        ((h * zoom) >> 8).max(1) as i32,
    );
    let scale: unsafe extern "C" fn(u32, u32) = transmute(SYMBOLS.image_set_zoom);
    let position: unsafe extern "C" fn(u32, i32, i32) = transmute(SYMBOLS.grid_set_position);
    if word(icon, 0x4c) != zoom || word(icon, 0x50) != zoom {
        scale(icon, zoom);
    }
    let x = word(OWNER, 28) as i32 + frame.x - width / 2;
    let y = word(OWNER, 32) as i32 + frame.y - height / 2;
    position(icon, x, y);
    platform::lvx_object_set_size(icon as _, width, height);
    if word(icon, 0x2c) & 1 != 0 {
        obj_clear_flag(icon, 1);
    }
    true
}
