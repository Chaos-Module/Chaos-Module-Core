// SPDX-License-Identifier: Apache-2.0
use super::*;
pub(super) use platform::n67_view::{child, count};
pub const IMAGE: u32 = 0x2c6825bc;
pub unsafe fn grid() -> u32 {
    let g = word(S.launcher_grid_slot as u32, 0);
    if is(g, 0x2c69e840) && live_record(g, 0x890) {
        g
    } else {
        0
    }
}
pub unsafe fn parent(p: u32) -> u32 {
    if !live_record(p, 36) {
        return 0;
    }
    let q = word(p, 4);
    if live_record(q, 36) {
        q
    } else {
        0
    }
}
pub unsafe fn rect(p: u32) -> (i32, i32, i32, i32) {
    if !live_record(p, 36) {
        return (0, 0, 0, 0);
    }
    let x = coord(p, 0);
    let y = coord(p, 1);
    (x, y, coord(p, 2) - x + 1, coord(p, 3) - y + 1)
}
pub unsafe fn flags(p: u32) -> u32 {
    word(p, 28)
}
pub unsafe fn notice_source(p: u32) -> Option<u32> {
    if !is(p, IMAGE) || !live_record(p, 40) {
        return None;
    }
    Some(word(p, 36))
}
pub unsafe fn invalidate(p: u32) {
    if live_record(p, 36) {
        platform::unary(S.display_obj_invalidate, p as _)
    }
}
pub unsafe fn drop_image(p: u32) {
    if p != 0 {
        platform::unary(S.image_cache_drop, p as _)
    }
}
pub unsafe fn clean<T>(_: *const T) {
    core::arch::asm!("dmb", options(nostack, preserves_flags))
}
type Callback = unsafe extern "C" fn(*mut c_void);
pub unsafe fn listen(p: u32, f: Callback, code: u32) -> bool {
    let s = word(p, 8);
    if s != 0 && (!live_record(s, 28) || half(s, 26) & 63 >= 62) {
        return false;
    }
    platform::subscribe(p as _, f as *const () as _, code, ptr::null_mut())
}
pub(super) use platform::n67_view::unlisten;
pub unsafe fn stable() -> bool {
    frame_idle() && grid() != 0
}
pub unsafe fn roots() -> [u32; 5] {
    let launcher = parent(grid());
    let outer = parent(parent(launcher));
    let row = child(outer, 1);
    let panes = child(row, 1);
    if child(child(outer, 2), 0) != launcher || launcher == 0 || !is(launcher, 0x2c6917c8) {
        return [0; 5];
    }
    [
        launcher,
        child(child(row, 2), 0),
        child(child(panes, 2), 0),
        child(child(parent(outer), 2), 0),
        child(child(panes, 1), 0),
    ]
}
pub fn alias(file: &[u8]) -> &[u8] {
    let key = file.strip_suffix(b".rle").unwrap_or(file);
    match key {
        b"clock" => b"worldclock",
        b"sport" => b"sports",
        b"sport_record" => b"sports_record",
        b"sport_lesson" => b"sports_course",
        b"sport_status" => b"sports_status",
        b"breathing" => b"breath",
        b"mihome" => b"mijia",
        b"stopwatch" => b"chronograph",
        b"xiaoai" => b"aivs",
        b"wechatpay" => b"wxpay",
        b"vitality_scale" => b"activities",
        _ => key,
    }
}
// Absolute LVGL coordinates, with the draw context's native clip left intact.
pub unsafe fn draw(event: *mut c_void, src: u32, x: i32, y: i32, w: u32, h: u32, zoom: u32) {
    draw_alpha(event, src, x, y, w, h, zoom, 255)
}
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn draw_alpha(event: *mut c_void, src: u32, x: i32, y: i32, w: u32, h: u32, zoom: u32, alpha: u8) {
    if src == 0 || w == 0 || h == 0 || w > 512 || h > 512 || zoom == 0 || zoom > 768 {
        return;
    }
    let ctx = event.cast::<u32>().add(4).read();
    if ctx == 0 {
        return;
    }
    let init: unsafe extern "C" fn(*mut u32) = transmute(S.draw_img_init);
    let render: unsafe extern "C" fn(u32, *const u32, *const i16, u32) = transmute(S.draw_img);
    let mut desc = [0u32; 6];
    init(desc.as_mut_ptr());
    desc[0] = zoom << 16;
    desc[1] = 0;
    // 3.1.190 appearance.toml: the initialized LVGL 8 image descriptor
    // stores opacity at byte 13. Only override it on the passive copies.
    if alpha != 255 {
        desc.as_mut_ptr().cast::<u8>().add(13).write(alpha);
    }
    let rect = [
        x as i16,
        y as i16,
        (x + w as i32 - 1) as i16,
        (y + h as i32 - 1) as i16,
    ];
    render(ctx, desc.as_ptr(), rect.as_ptr(), src)
}
