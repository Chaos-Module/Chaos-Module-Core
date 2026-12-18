// SPDX-License-Identifier: Apache-2.0
//! The stock battery draws a black I8 cutout over the live percentage.
//! Replace only that source, leaving native state and charging art intact.
use super::super::texture::{Batch, Texture};
use super::{
    child, count, data_range, invalidate, listen, object, read_indexed, rect, style, unlisten,
    word, S,
};
use core::{ffi::c_void, ptr};

const PATH: &[u8] = b"/resource/app/common/icon/charge_cont.bin\0";
static mut TEMPLATE: [u8; 3328] = [0; 3328];
static mut LOADED: bool = false;
static mut MASK: Texture = Texture::EMPTY;
static mut TARGET: u32 = 0;
static mut ORIGINAL: u32 = 0;
static mut LAST: Option<(u32, i32, i32)> = None;
static mut SCAN: Option<(u32, u32)> = None;

unsafe fn find(root: u32) -> u32 {
    for i in 0..count(root) {
        let bar = child(root, i);
        if !object(bar) {
            continue;
        }
        for j in 0..count(bar) {
            let p = child(bar, j);
            if p == 0 || word(p, 0) != S.home_battery_class as u32 {
                continue;
            }
            let src = word(p, 52);
            if super::super::resource_range(src, PATH.len())
                && PATH
                    .iter()
                    .enumerate()
                    .all(|(k, &v)| ((src as *const u8).add(k)).read_volatile() == v)
            {
                return p;
            }
        }
    }
    0
}

unsafe extern "C" fn gone(e: *mut c_void) {
    if !e.is_null() && e.cast::<u32>().read() == TARGET && e.cast::<u32>().add(1).read() == TARGET {
        detach(true);
    }
}

unsafe fn detach(deleting: bool) {
    let p = TARGET;
    TARGET = 0;
    LAST = None;
    SCAN = None;
    if p == 0 {
        return;
    }
    if !deleting {
        unlisten(p, gone);
    }
    if word(p, 52) == (&*ptr::addr_of!(MASK)).handle() {
        ((p + 52) as *mut u32).write_volatile(ORIGINAL);
        if !deleting {
            invalidate(p);
        }
    }
}

pub(crate) unsafe fn clear() {
    detach(false);
}

pub(crate) unsafe fn retire(batch: &mut Batch) -> bool {
    TARGET != 0 || (&mut *ptr::addr_of_mut!(MASK)).retire(batch)
}

pub(crate) unsafe fn update(
    root: u32,
    frame: &[u32; 336 * 480],
    epoch: u32,
    now: u32,
    sliding: bool,
    batch: &mut Batch,
) -> bool {
    if root == 0 {
        return false;
    }
    if TARGET == 0 {
        if sliding || SCAN.is_some_and(|(r, t)| r == root && now.wrapping_sub(t) < 500) {
            return false;
        }
        SCAN = Some((root, now));
        let p = find(root);
        if p == 0 {
            return false;
        }
        if !LOADED {
            LOADED = read_indexed(PATH, 64, 36, &mut *ptr::addr_of_mut!(TEMPLATE));
            if !LOADED {
                return false;
            }
        }
        if !listen(p, gone, 36) {
            return false;
        }
        ORIGINAL = word(p, 52);
        TARGET = p;
    }
    let p = TARGET;
    let bar = word(p, 4);
    let src = word(p, 52);
    let mask = &mut *ptr::addr_of_mut!(MASK);
    if !data_range(bar as usize, 64)
        || word(bar, 4) != root
        || (src != ORIGINAL && src != mask.handle())
    {
        detach(false);
        return false;
    }
    let (mut x, mut y, w, h) = rect(p);
    if (w, h) != (62, 32) {
        return false;
    }
    x = x.saturating_sub(style(p, 0x68) as i32).saturating_sub(2);
    y = y.saturating_sub(style(p, 0x69) as i32).saturating_sub(1);
    let key = (epoch, x, y);
    if !(-63..336).contains(&x)
        || !(-35..480).contains(&y)
        || (LAST == Some(key) && src == mask.handle())
    {
        return false;
    }
    let template = &*ptr::addr_of!(TEMPLATE);
    let Some(handle) = mask.paint(batch, 64, 36, false, |out| {
        for (i, pixel) in out.iter_mut().enumerate() {
            let index = template[1024 + i] as usize * 4;
            let color = u32::from_le_bytes(template[index..index + 4].try_into().unwrap());
            *pixel = if color & 0xffffff == 0 {
                let col = (x + (i % 64) as i32).clamp(0, 335) as usize;
                let row = (y + (i / 64) as i32).clamp(0, 479) as usize;
                (color & 0xff000000) | (frame[row * 336 + col] & 0xffffff)
            } else {
                color
            };
        }
    }) else {
        return false;
    };
    ((p + 52) as *mut u32).write_volatile(handle);
    LAST = Some(key);
    invalidate(p);
    true
}
