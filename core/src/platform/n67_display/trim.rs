// SPDX-License-Identifier: Apache-2.0
//! .190 uses an opaque battery widget and an indexed notification image
//! with an opaque black palette entry. Keep the original sources intact.
use super::*;
use home::{child, listen, notice_source, unlisten};
static mut BATTERY: u32 = 0;
static mut ALPHA: u32 = 0;
// The native widget draws charge_cont.bin last, a black inverse mask
// occupying its entire rectangular extent. Repaint only those mask pixels
// with the current backdrop, leaving charge, outline and percentage native.
static mut MASK: [u32; 256 + 64 * 36 / 4] = [0; 256 + 64 * 36 / 4];
static mut PATCH: [u32; 64 * 36] = [0; 64 * 36];
static mut PATCH_DESC: [u32; 3] = [0; 3];
unsafe fn load_mask() -> bool {
    if PATCH_DESC[0] != 0 {
        return true;
    }
    let fd = platform::fs_open(
        b"/system/image/common.res\0".as_ptr(),
        platform::O_RDONLY,
        0,
    );
    if fd < 0 {
        return false;
    }
    let mut index = [0u32; 3];
    let mut header = 0u32;
    let ok = seek(fd, 16 + 10 * 12)
        && platform::fs_read(fd, index.as_mut_ptr().cast(), 12) == 12
        && index == [0x13b9153c, 48432, 3332]
        && seek(fd, index[1])
        && platform::fs_read(fd, ptr::addr_of_mut!(header).cast(), 4) == 4
        && header == 10 | 64 << 10 | 36 << 21
        && platform::fs_read(fd, ptr::addr_of_mut!(MASK).cast(), 3328) == 3328;
    platform::fs_close(fd);
    if !ok || MASK[0] != 0 || MASK[16] != 0xff000000 {
        return false;
    }
    PATCH_DESC = [
        5 | 64 << 10 | 36 << 21,
        64 * 36 * 4,
        ptr::addr_of!(PATCH) as u32,
    ];
    true
}
unsafe extern "C" fn battery(e: *mut c_void) {
    let p = platform::motion_event_object(e) as u32;
    if p == 0 || p != BATTERY {
        return;
    }
    match platform::lv_event_get_code(e) {
        35 => {
            BATTERY = 0;
            return;
        }
        22 => {}
        _ => return,
    }
    if word(p, 36) != 0x2c698bf4 {
        return;
    }
    let Some((pixels, dx, dy)) = scene::control_background() else {
        return;
    };
    let (x, y, w, h) = home::rect(p);
    if w != 62 || h != 32 {
        return;
    }
    let (x, y) = (x - 2, y - 1);
    if x >= 336 || x + 64 <= 0 || y >= 480 || y + 36 <= 0 {
        return;
    }
    for i in 0..64 * 36 {
        let idx = (MASK[256 + i / 4] >> ((i % 4) * 8)) & 255;
        let sx = (x - dx + (i % 64) as i32).clamp(0, 335) as usize;
        let sy = (y - dy + (i / 64) as i32).clamp(0, 479) as usize;
        PATCH[i] = (MASK[idx as usize] & 0xff000000) | (pixels[sy * 336 + sx] & 0xffffff);
    }
    let src = ptr::addr_of!(PATCH_DESC) as u32;
    home::drop_image(src);
    home::clean(ptr::addr_of!(PATCH));
    home::draw(e, src, x, y, 64, 36, 256)
}
static mut NOTICE: u32 = 0;
static mut DATA: [u32; 256 + 96 * 96 / 4] = [0; 256 + 96 * 96 / 4];
static mut DESC: [u32; 3] = [0; 3];
const EMPTY: &[u8] = b"S:/system/image/notifications/no_message.bin\0";
unsafe extern "C" fn gone(e: *mut c_void) {
    let p = platform::motion_event_object(e) as u32;
    if p == NOTICE {
        NOTICE = 0
    }
}
unsafe fn opacity(p: u32) -> u32 {
    let get: unsafe extern "C" fn(u32, u32, u32) -> u32 = transmute(S.style_get);
    get(p, 0, 33)
}
unsafe fn prepare() -> bool {
    if DESC[0] != 0 {
        return true;
    }
    let fd = platform::fs_open(
        b"/system/image/notifications.res\0".as_ptr(),
        platform::O_RDONLY,
        0,
    );
    if fd < 0 {
        return false;
    }
    let mut index = [0u32; 3];
    let mut header = 0u32;
    let ok = seek(fd, 16 + 16 * 12)
        && platform::fs_read(fd, index.as_mut_ptr().cast(), 12) == 12
        && index == [0x4055c868, 47948, 10244]
        && seek(fd, index[1])
        && platform::fs_read(fd, ptr::addr_of_mut!(header).cast(), 4) == 4
        && header == 10 | 96 << 10 | 96 << 21
        && platform::fs_read(fd, ptr::addr_of_mut!(DATA).cast(), 10240) == 10240;
    platform::fs_close(fd);
    if !ok {
        return false;
    }
    let black = (DATA[256] & 255) as usize;
    if DATA[black] != 0xff000000 {
        return false;
    }
    DATA[black] = 0;
    DESC = [header, 10240, ptr::addr_of!(DATA) as u32];
    home::clean(ptr::addr_of!(DATA));
    true
}
pub(super) unsafe fn poll(control: u32, notice: u32) {
    let b = child(child(control, 0), 1);
    if BATTERY != b {
        if BATTERY != 0 {
            unlisten(BATTERY, battery);
            home::invalidate(BATTERY);
            if opacity(BATTERY) == 0 {
                platform::lv_obj_set_style_bg_opa(BATTERY as _, ALPHA as u8, 0)
            }
            BATTERY = 0
        }
        if is(b, 0x2c699920)
            && live_record(b, 104)
            && word(b, 36) == 0x2c698bf4
            && load_mask()
            && listen(b, battery, 0)
        {
            BATTERY = b;
            ALPHA = opacity(b);
            platform::lv_obj_set_style_bg_opa(b as _, 0, 0)
        }
    }
    let icon = child(notice, 0);
    let src = ptr::addr_of!(DESC) as u32;
    if NOTICE != 0 && (NOTICE != icon || notice_source(NOTICE) != Some(src)) {
        unlisten(NOTICE, gone);
        if notice_source(NOTICE) == Some(src) {
            platform::lv_image_set_src(NOTICE as _, EMPTY.as_ptr().cast())
        }
        NOTICE = 0;
    }
    if NOTICE == 0 {
        if let Some(s) = notice_source(icon) {
            if readable(s, EMPTY.len() as u32)
                && core::slice::from_raw_parts(s as *const u8, EMPTY.len()) == EMPTY
                && prepare()
                && listen(icon, gone, 35)
            {
                NOTICE = icon;
                platform::lv_image_set_src(icon as _, src as _)
            }
        }
    }
}
