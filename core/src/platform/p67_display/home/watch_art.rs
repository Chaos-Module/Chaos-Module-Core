// SPDX-License-Identifier: Apache-2.0
//! The watch stores a control's state, glyph and disk in one image. Keep the
//! native child order and let the firmware continue to replace that image.
use super::super::{
    resource_range,
    texture::{Batch, Texture},
};
use super::{
    child, count, flags, invalidate, listen, object, platform, read_indexed, rect, unlisten, valid,
    watch_indexed, word, S,
};
use crate::ui::{SCREEN_H as H, SCREEN_W as W};
use core::{ffi::c_void, ptr};

const PREFIX: &[u8] = b"/resource/app/control_center/";
const LIMIT: usize = 21; // up to sixteen controls, four indicators and one mask
const PATH: usize = 72;
const HEIGHT: usize = 48;
const SCREEN: usize = (W * H) as usize;
#[derive(Clone, Copy)]
struct Binding {
    node: u32,
    path: [u8; PATH],
    seen: bool,
}
const EMPTY: Binding = Binding {
    node: 0,
    path: [0; PATH],
    seen: false,
};
static mut LINKS: [Binding; LIMIT] = [EMPTY; LIMIT];
static mut IMAGES: [Texture; LIMIT] = [const { Texture::EMPTY }; LIMIT];
static mut PENDING: bool = false;
static mut MASK: [u8; 1024 + 96 * HEIGHT] = [0; 1024 + 96 * HEIGHT];
static mut BATTERY: Option<(usize, u32, i32, i32, i32)> = None;

unsafe fn stock_path(src: u32) -> Option<[u8; PATH]> {
    if !resource_range(src, PATH) {
        return None;
    }
    let mut path = [0; PATH];
    for (i, byte) in path.iter_mut().enumerate() {
        *byte = (src as *const u8).add(i).read_volatile();
        if *byte == 0 {
            let name = path[..i].strip_prefix(PREFIX)?.strip_suffix(b".bin")?;
            return (!name.is_empty()
                && name.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_'))
            .then_some(path);
        }
    }
    None
}

unsafe fn detached(i: usize) {
    LINKS[i] = EMPTY;
    if BATTERY.is_some_and(|(slot, ..)| slot == i) {
        BATTERY = None;
    }
    PENDING = true;
}
unsafe extern "C" fn gone(e: *mut c_void) {
    if e.is_null() || e.cast::<u32>().read() != e.cast::<u32>().add(1).read() {
        return;
    }
    let p = platform::motion_event_object(e) as u32;
    if let Some(i) = (0..LIMIT).find(|&i| LINKS[i].node == p) {
        detached(i);
    }
}
unsafe fn release(i: usize) {
    let p = LINKS[i].node;
    if p == 0 {
        return;
    }
    if word(p, 52) == IMAGES[i].handle() {
        // File sources are owned copies. Let the image widget allocate its
        // own string again before releasing the borrowed descriptor.
        platform::lv_image_set_src(p as _, LINKS[i].path.as_ptr().cast());
        if word(p, 52) == IMAGES[i].handle() {
            return;
        }
    }
    unlisten(p, gone);
    detached(i);
}
pub(crate) unsafe fn clear() {
    for i in 0..LIMIT {
        release(i);
    }
}
pub(crate) unsafe fn pending() -> bool {
    PENDING
}
pub(crate) unsafe fn retire(batch: &mut Batch) -> bool {
    PENDING = false;
    for i in 0..LIMIT {
        if LINKS[i].node == 0 && !IMAGES[i].retire(batch) {
            PENDING = true;
        }
    }
    !PENDING
}

unsafe fn tile_art(p: u32) -> Option<u32> {
    if !object(p) || count(p) != 3 {
        return None;
    }
    let art = child(p, 0);
    let (x, y, w, h) = rect(p);
    if !valid(art)
        || word(art, 0) != S.control_art_class as u32
        || w != 128
        || !matches!(h, 128 | 180)
        || rect(art) != (x, y, 128, 128)
    {
        return None;
    }
    // Edit mode adds the label below the disk. Ignore intermediate layouts
    // while the OS is moving the control between the two grids.
    for i in 1..=2 {
        let badge = child(p, i);
        if !valid(badge) || (flags(badge) & 1 == 0) != (h == 180) {
            return None;
        }
    }
    Some(art)
}
pub(crate) unsafe fn is_tile(p: u32) -> bool {
    tile_art(p).is_some_and(|art| {
        (0..LIMIT).any(|i| LINKS[i].node == art && word(art, 52) == IMAGES[i].handle())
    })
}

// Unlike the status images, the black separator is an ordinary styled
// object. Only touch the spacer between the radio group and the battery.
pub(crate) unsafe fn separator(root: u32, bar: u32) -> Option<u32> {
    if count(root) < 3 || child(root, 0) != bar || !object(bar) || count(bar) != 6 {
        return None;
    }
    let dot = child(bar, 3);
    let battery = child(bar, 4);
    if !object(dot) || count(dot) != 0 || !object(battery) || count(battery) != 2 {
        return None;
    }
    let (_, _, w, h) = rect(dot);
    ((w, h) == (8, 8)).then_some(dot)
}

// The battery is a cutout on top of a live native percentage. Making every
// black pixel transparent would expose its rectangular white backing.
unsafe fn paint_mask(
    i: usize,
    p: u32,
    frame: &[u32; SCREEN],
    epoch: u32,
    batch: &mut Batch,
) -> Option<u32> {
    let (x, y, w, h) = rect(p);
    if !matches!(w, 64 | 96) || h != 48 || x.unsigned_abs() > 4096 || y.unsigned_abs() > 4096 {
        return None;
    }
    let width = w as usize;
    let mask = &*ptr::addr_of!(MASK);
    let handle = IMAGES[i].paint(batch, width, HEIGHT, false, |out| {
        for (j, v) in out.iter_mut().enumerate() {
            let k = mask[1024 + j] as usize * 4;
            let c = u32::from_le_bytes(mask[k..k + 4].try_into().unwrap());
            *v = if c & 0xffffff == 0 {
                let px = (x + (j % width) as i32).clamp(0, W - 1) as usize;
                let py = (y + (j / width) as i32).clamp(0, H - 1) as usize;
                c & 0xff000000 | frame[py * W as usize + px] & 0xffffff
            } else {
                c
            };
        }
    })?;
    BATTERY = Some((i, epoch, x, y, w));
    Some(handle)
}

#[derive(Clone, Copy)]
enum Kind {
    Tile(u32),
    Status,
    Mask,
}
struct Scan<'a> {
    frame: Option<&'a [u32; SCREEN]>,
    epoch: u32,
    batch: &'a mut Batch,
    dirty: bool,
}
impl Scan<'_> {
    unsafe fn visit(&mut self, p: u32, kind: Kind) {
        let (x, y, w, h) = rect(p);
        let src = word(p, 52);
        if let Some(i) = (0..LIMIT).find(|&j| LINKS[j].node == p) {
            if src == IMAGES[i].handle() {
                LINKS[i].seen = true;
                if let Some(frame) = self.frame.filter(|_| matches!(kind, Kind::Mask)) {
                    // A change between charging and normal layouts can precede
                    // the new file source. Never stretch a cached 64px mask.
                    if !BATTERY.is_some_and(|(slot, _, _, _, width)| slot == i && width == w) {
                        release(i);
                        self.dirty = true;
                        return;
                    }
                    if BATTERY != Some((i, self.epoch, x, y, w))
                        && paint_mask(i, p, frame, self.epoch, self.batch).is_some()
                    {
                        invalidate(p);
                        self.dirty = true;
                    }
                }
                return;
            }
            // An OS toggle already supplied a fresh path. Do not restore the
            // previous state over it, even if the replacement fails to load.
            release(i);
        }
        let Some(path) = stock_path(src) else {
            return;
        };
        let Some(i) = (0..LIMIT).find(|&i| LINKS[i].node == 0) else {
            return;
        };
        let handle = match kind {
            Kind::Mask => {
                let Some(frame) = self.frame else {
                    return;
                };
                if matches!(BATTERY, Some(_))
                    || !matches!(w, 64 | 96)
                    || h != 48
                    || !path[PREFIX.len()..].starts_with(b"Battery")
                {
                    return;
                }
                let buf = &mut (&mut *ptr::addr_of_mut!(MASK))[..1024 + w as usize * HEIGHT];
                if !read_indexed(&path, w as u8, 48, buf) {
                    return;
                }
                paint_mask(i, p, frame, self.epoch, self.batch)
            }
            Kind::Status | Kind::Tile(_) => {
                if matches!(kind, Kind::Status) && (w, h) != (48, 48) {
                    return;
                }
                IMAGES[i].indexed(self.batch, w as u8, h as u8, |buf| {
                    if !read_indexed(&path, w as u8, h as u8, buf) {
                        return false;
                    }
                    if let Kind::Tile(opacity) = kind {
                        return watch_indexed::soften_tile(buf, opacity);
                    }
                    let white = buf[1024..]
                        .iter()
                        .map(|&index| usize::from(index) * 4)
                        .filter(|&k| {
                            buf[k + 3] == 255 && buf[k] == buf[k + 1] && buf[k] == buf[k + 2]
                        })
                        .map(|k| buf[k])
                        .max()
                        .unwrap_or(0);
                    watch_indexed::remove_black(buf, white);
                    true
                })
            }
        };
        let Some(handle) = handle else {
            return;
        };
        if !listen(p, gone, 36) {
            detached(i);
            return;
        }
        LINKS[i] = Binding {
            node: p,
            path,
            seen: true,
        };
        platform::lv_image_set_src(p as _, handle as _);
        if word(p, 52) != handle {
            release(i);
            return;
        }
        self.dirty = true;
    }
}

pub(crate) unsafe fn update(
    root: u32,
    header: bool,
    opacity: Option<u32>,
    frame: Option<&[u32; SCREEN]>,
    epoch: u32,
    batch: &mut Batch,
) -> bool {
    for link in &mut *ptr::addr_of_mut!(LINKS) {
        link.seen = false;
    }
    let mut scan = Scan {
        frame,
        epoch,
        batch,
        dirty: false,
    };
    if root != 0 && count(root) >= 3 {
        let bar = child(root, 0);
        if header && object(bar) && flags(bar) & 1 == 0 && count(bar) <= 12 {
            for n in 0..count(bar) {
                let p = child(bar, n);
                if !valid(p) || flags(p) & 1 != 0 {
                    continue;
                }
                if word(p, 0) == S.control_status_class as u32 {
                    scan.visit(p, Kind::Status);
                } else if object(p) && count(p) == 2 {
                    let mask = child(p, 1);
                    if valid(mask) && word(mask, 0) == S.home_img_class as u32 {
                        scan.visit(mask, Kind::Mask);
                    }
                }
            }
        }
        if let Some(alpha) = opacity {
            // The second grid contains the controls available to add back.
            for index in [2, 4] {
                if count(root) <= index {
                    continue;
                }
                let grid = child(root, index);
                if !object(grid) || flags(grid) & 1 != 0 {
                    continue;
                }
                for n in 0..count(grid).min(16) {
                    if let Some(art) = tile_art(child(grid, n)) {
                        scan.visit(art, Kind::Tile(alpha));
                    }
                }
            }
        }
    }
    for i in 0..LIMIT {
        if LINKS[i].node != 0 && !LINKS[i].seen {
            release(i);
            scan.dirty = true;
        }
    }
    scan.dirty
}
