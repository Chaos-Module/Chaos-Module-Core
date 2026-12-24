// SPDX-License-Identifier: Apache-2.0
// Original Chaos authors, reused by permission. WenHuaYiYang/Chaos-Module
// b2dcd6b9315552d5becce52a2181cc322f8f9a51 supervisor/src/fw_api/home.rs and fw_api/honeycomb.rs (panel identity and selector anchor)

//! Resolve every native panel independently. Never walk an old panel pointer
//! after teardown. Scene views are children of verified native containers only.
use super::data_range;
use crate::{generated_symbols::SYMBOLS as S, platform};
use core::{mem::transmute, ptr};
fn valid(p: u32) -> bool {
    data_range(p as usize, 64)
}
unsafe fn word(p: u32, off: u32) -> u32 {
    ptr::read_volatile((p + off) as *const u32)
}
pub(crate) unsafe fn count(p: u32) -> u32 {
    let f: unsafe extern "C" fn(u32) -> u32 = transmute(S.child_count);
    if !valid(p) {
        return 0;
    }
    let n = f(p);
    if n > 128 {
        0
    } else {
        n
    }
}
pub(crate) unsafe fn child(p: u32, i: u32) -> u32 {
    let f: unsafe extern "C" fn(u32, u32) -> u32 = transmute(S.child_at);
    let c = f(p, i);
    if valid(c) && word(c, 4) == p {
        c
    } else {
        0
    }
}
pub(crate) unsafe fn contains(p: u32, c: u32) -> bool {
    c != 0 && (0..count(p)).any(|i| child(p, i) == c)
}
/// Return the direct parent object pointer stored at offset 4 of an LVGL object.
/// Used to escape home_box clipping: the s541 LAYER must be parented to the
/// launcher panel content container (parent of roots[0]), not the home_box itself.
pub(crate) unsafe fn parent(obj: u32) -> u32 {
    if valid(obj) { word(obj, 4) } else { 0 }
}
pub(crate) unsafe fn button(p: u32) -> bool {
    valid(p) && word(p, 0) == S.home_button_class as u32
}
pub(crate) unsafe fn object(p: u32) -> bool {
    valid(p) && word(p, 0) == S.home_page_class as u32
}
#[cfg(not(chaos_p67_v4))]
pub(crate) unsafe fn widget_list(p: u32) -> bool {
    valid(p) && word(p, 0) == S.home_widget_list_class as u32
}
#[cfg(chaos_p65)]
#[path = "home/watch_art.rs"]
pub(crate) mod watch_art;
#[cfg(chaos_p65)]
#[path = "home/watch_indexed.rs"]
mod watch_indexed;
#[cfg(chaos_p65)]
#[path = "home/watch.rs"]
mod watch;
#[cfg(chaos_p65)]
pub(crate) use watch::{dial_id, launcher_still, launcher_view, preview, refresh, roots};

#[cfg(not(chaos_p65))]
pub(crate) unsafe fn dial_id() -> u32 {
    word(S.home_dial_id as u32, 0)
}
pub(crate) unsafe fn style(p: u32, prop: u32) -> u32 {
    let f: unsafe extern "C" fn(u32, u32, u32) -> u32 = transmute(S.obj_get_style_value);
    f(p, 0, prop)
}
pub(crate) unsafe fn set(p: u32, prop: u32, val: u32) {
    let f: unsafe extern "C" fn(u32, u32, u32, u32) = transmute(S.home_style_set);
    f(p, prop, val, 0);
}
pub(crate) unsafe fn flags(p: u32) -> u32 {
    word(p, 0x2c)
}
pub(crate) unsafe fn rect(p: u32) -> (i32, i32, i32, i32) {
    let x = word(p, 0x1c) as i32;
    let y = word(p, 0x20) as i32;
    (
        x,
        y,
        (word(p, 0x24) as i32).wrapping_sub(x).wrapping_add(1),
        (word(p, 0x28) as i32).wrapping_sub(y).wrapping_add(1),
    )
}
#[cfg(chaos_p67_v4)]
mod panels;
#[cfg(chaos_p67_v4)]
pub(crate) use panels::{launcher_still, roots};

#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
unsafe fn page(desc: u32, key: u32) -> u32 {
    let p = word(desc, 0x30);
    if word(desc, 0x14) == key && word(desc, 0x28) & 255 != 4 && valid(p) {
        p
    } else {
        0
    }
}
#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
pub(crate) unsafe fn roots() -> [u32; 5] {
    let mut out = [0; 5];
    out[4] = page(S.home_notifications as u32, 0x140001);
    let desc = S.home_scene as u32;
    let home = page(desc, 0x100000);
    if home == 0 || word(desc, 0x28) >> 16 & 255 != 2 || word(desc, 0x24) != 0 {
        return out;
    }
    for (i, slot) in [
        S.launcher_root_slot,
        S.home_control_root,
        S.home_widget_root,
        S.home_notice_root,
    ]
    .into_iter()
    .enumerate()
    {
        let record = S.home_panel_table as u32 + [40, 20, 0, 60][i];
        let panel = word(record, 0);
        let content = word(record, 12);
        if !valid(panel) || !valid(content) || word(content, 4) != panel {
            continue;
        }
        let mut ancestor = panel;
        for _ in 0..5 {
            if ancestor == home || !object(ancestor) {
                break;
            }
            ancestor = word(ancestor, 4);
        }
        if ancestor != home {
            continue;
        }
        let fixed = word(slot as u32, 0);
        let matches = |item: u32| {
            valid(item) && word(item, 0) == S.home_box_class as u32 && word(item, 4) == content
        };
        if matches(fixed) && contains(content, fixed) {
            out[i] = fixed;
        } else if let Some(found) = (0..count(content).min(16))
            .map(|j| child(content, j))
            .find(|&o| matches(o))
        {
            out[i] = found;
        }
    }
    out
}
pub(crate) unsafe fn style_button(root: u32) -> u32 {
    if root == 0 || super::launcher_root() as u32 != root {
        return 0;
    }
    let grid = word(S.launcher_grid_slot as u32, 0);
    if word(grid, 0) != S.launcher_grid_class as u32 || !matches!(super::grid::mode(grid), 1..=3) {
        return 0;
    }
    let btn = super::grid::style_button(grid);
    if contains(root, btn) && button(btn) {
        btn
    } else {
        0
    }
}
/// A watch launcher is already a full activity. Band launchers need the
/// surrounding scroll container to escape the home-box clip.
pub(crate) unsafe fn selector_parent(root: u32) -> u32 {
    if cfg!(chaos_p65) { root } else { parent(root) }
}
/// The overlay belongs to the panel content. All stock coordinates are
/// absolute, including when the home box is part-way through a scroll.
pub(crate) unsafe fn selector_anchor(button: u32, parent: u32) -> Option<(i32, i32)> {
    let (left, top, w, h) = rect(button);
    let (px, py, _, _) = rect(parent);
    if !(1..=crate::ui::SCREEN_W).contains(&w) || !(1..=crate::ui::SCREEN_H).contains(&h) {
        return None;
    }
    let x = left.checked_add((w - 288) / 2)?.checked_sub(px)?;
    let mut y = top.checked_add((h - 96) / 2 - 16)?;
    if let Some(end) = super::grid::content_end() {
        let compact = end.saturating_add(16).min(y);
        y = compact.saturating_add(y.saturating_sub(compact) / 2);
    }
    Some((x, y.checked_sub(py)?))
}
pub(crate) use super::layout::{preference, select};
pub(crate) unsafe fn clean<T>(p: *const T) {
    let f: unsafe extern "C" fn(u32, *const u8, u32) -> i32 = transmute(S.home_cache_clean);
    f(1, p.cast(), core::mem::size_of::<T>() as u32);
    core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
}
/// Clean an arbitrary-length buffer (for pixel data whose size is not a single type).
pub(crate) unsafe fn clean_buf(p: *const u8, n: usize) {
    let f: unsafe extern "C" fn(u32, *const u8, u32) -> i32 = transmute(S.home_cache_clean);
    f(1, p, n as u32);
    core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
}
pub(crate) unsafe fn drop_image(p: u32) {
    let invalidate: unsafe extern "C" fn(u32) = transmute(S.image_cache_drop);
    invalidate(p);
}
#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
pub(super) unsafe fn launcher_still() -> bool {
    ptr::read_volatile(S.launcher_transition_slot as *const u8) == 0
}
pub(crate) unsafe fn stable() -> bool {
    launcher_still() && platform::p67_transitions::frame_idle()
}
#[cfg(chaos_p67_v4)]
pub(crate) use panels::refresh;
#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
pub(crate) unsafe fn preview(i: usize, root: u32) -> Option<(u32, u32)> {
    if root == 0 || !(1..=3).contains(&i) {
        return None;
    }
    let slot = [
        S.home_cc_preview,
        S.home_widget_preview,
        S.home_notice_preview,
    ][i - 1];
    let image = word(slot as u32, 0);
    if !contains(word(root, 4), image) || word(image, 0) != S.home_img_class as u32 {
        return None;
    }
    let buffer = word(image, 0x34);
    if !data_range(buffer as usize, 28)
        || word(buffer, 0) & 65535 != 0x0f19
        || word(buffer, 4) != (480 << 16 | 336)
        || word(buffer, 8) & 65535 != 1008
        || !(483840..=1048576).contains(&word(buffer, 12))
        || !data_range(word(buffer, 16) as usize, 483840)
    {
        return None;
    }
    if i < 3 && word(slot as u32, 4) != buffer {
        return None;
    }
    Some((image, buffer))
}
#[cfg(chaos_p67_v4)]
pub(crate) unsafe fn preview(i: usize, root: u32) -> Option<(u32, u32)> {
    if i != 3 || root == 0 { return None; }
    panels::preview(root)
}
#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
pub(crate) unsafe fn refresh(i: usize, root: u32) {
    let Some((image, buffer)) = preview(i, root) else { return };
    let capture: unsafe extern "C" fn(u32, u32, u32) -> u32 = transmute(S.home_redraw);
    if capture(root, 15, buffer) == 1 {
        drop_image(buffer);
        platform::lv_image_set_src(image as _, buffer as _);
    }
}

type Callback = unsafe extern "C" fn(*mut core::ffi::c_void);
pub(crate) unsafe fn listen(p: u32, cb: Callback, event: u32) -> bool {
    platform::subscribe(p as _, cb as *const () as _, event, ptr::null_mut())
}
pub(crate) unsafe fn unlisten(p: u32, cb: Callback) {
    let remove: unsafe extern "C" fn(u32, Callback) -> u32 = transmute(S.obj_remove_event_callback);
    remove(p, cb);
}
pub(crate) unsafe fn moving(roots: &[u32; 5]) -> bool {
    for &p in &roots[..4] {
        if p == 0 {
            continue;
        }
        let (x, y, _, _) = rect(p);
        if x.unsigned_abs() < crate::ui::SCREEN_W as u32 && y.unsigned_abs() < crate::ui::SCREEN_H as u32 && (x != 0 || y != 0) {
            return true;
        }
    }
    false
}

// P67 stock empty-list asset. Only read the exact firmware-owned
// resource. No file path or native object is supplied by a Cube.
pub(crate) const NOTICE_PATH: &[u8] = b"/resource/app/notifications/no_message.bin\0";
// Populated notifications mount their own scrolling xwin below the
// notification root. This container is distinct from the empty-state image.
pub(crate) unsafe fn notice_container(node: u32) -> bool {
    if !valid(node) {
        return false;
    }
    if word(node, 0) == S.home_box_class as u32 {
        return true;
    }
    #[cfg(not(chaos_p67_v4))]
    if widget_list(node) {
        return true;
    }
    false
}
pub(crate) unsafe fn notice_source(obj: u32) -> Option<u32> {
    if valid(obj) && word(obj, 0) == S.home_img_class as u32 {
        Some(word(obj, 0x34))
    } else {
        None
    }
}
pub(crate) unsafe fn is_notice_path(src: u32) -> bool {
    if !super::resource_range(src, NOTICE_PATH.len()) {
        return false;
    }
    NOTICE_PATH
        .iter()
        .enumerate()
        .all(|(i, &b)| ptr::read_volatile((src as *const u8).add(i)) == b)
}
const NOTICE_H: usize = if cfg!(chaos_p65) { 100 } else { 96 };
const NOTICE_BYTES: usize = 1024 + 96 * NOTICE_H;
#[repr(C, align(64))]
struct Asset {
    header: [u32; 16],
    payload: [u8; NOTICE_BYTES],
}
static mut EMPTY: Asset = Asset {
    header: [0; 16],
    payload: [0; NOTICE_BYTES],
};
pub(crate) unsafe fn notification_image() -> u32 {
    let asset = &mut *ptr::addr_of_mut!(EMPTY);
    if asset.header[0] != 0 {
        return asset.header.as_ptr() as u32;
    }
    if !read_indexed(NOTICE_PATH, 96, NOTICE_H as u8, &mut asset.payload) {
        return 0;
    }
    #[cfg(chaos_p65)]
    watch_indexed::remove_black(&mut asset.payload, 51);
    #[cfg(not(chaos_p65))]
    for color in asset.payload[..1024].chunks_exact_mut(4) {
        if color[..3] == [0, 0, 0] {
            color[3] = 0
        }
    }
    asset.header[..5].copy_from_slice(&[
        0x0a19,
        (NOTICE_H as u32) << 16 | 96,
        96,
        NOTICE_BYTES as u32,
        asset.payload.as_ptr() as u32,
    ]);
    clean(asset);
    asset.header.as_ptr() as u32
}

pub(crate) unsafe fn invalidate(obj: u32) {
    let f: unsafe extern "C" fn(u32) = transmute(S.surface_invalidate);
    f(obj);
}

// A watch edit tile also contains a caption. Limit the glass to the disk
// without moving any of the stock touch targets, badges or labels.
pub(crate) unsafe fn control_rect(target: u32) -> (i32, i32, i32, i32) {
    let bounds = rect(target);
    #[cfg(chaos_p65)]
    if bounds.3 == 180 && watch_art::is_tile(target) {
        return (bounds.0, bounds.1, 128, 128);
    }
    bounds
}

pub(crate) unsafe fn draw_glass(
    event: *mut core::ffi::c_void, target: u32, texture: u32,
    width: usize, height: usize, scale: usize,
) {
    let e = event.cast::<u32>();
    if target == 0 || e.read() != target || e.add(1).read() != target {
        return;
    }
    let layer = e.add(4).read();
    let (x, y, w, h) = control_rect(target);
    if !data_range(layer as usize, 120) || w != (width * scale) as i32
        || h != (height * scale) as i32 || x.unsigned_abs() > 4096 || y.unsigned_abs() > 4096 {
        return;
    }
    let init: unsafe extern "C" fn(*mut u32) = transmute(S.surface_image_init);
    let submit: unsafe extern "C" fn(u32, *const u32, *const i32) = transmute(S.surface_draw_image);
    let mut d = [0u32; 28];
    init(d.as_mut_ptr());
    d[7] = texture;
    d[12] = 256 * scale as u32;
    d[13] = d[12];
    let area = [x, y, x + width as i32 - 1, y + height as i32 - 1];
    submit(layer, d.as_ptr(), area.as_ptr());
}

#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
pub(crate) mod battery;

#[cfg(chaos_p65)]
unsafe fn read_indexed(path: &[u8], w: u8, h: u8, payload: &mut [u8]) -> bool {
    // Only called by the UI owner for validated stock resource names. Bound
    // both file size and short reads, including a final EOF check.
    static mut SCRATCH: [u8; watch_indexed::MAX + 512] = [0; watch_indexed::MAX + 512];
    if path.last() != Some(&0) { return false; }
    let fd = platform::fs_open(path.as_ptr(), platform::O_RDONLY, 0);
    if fd < 0 { return false; }
    let file = &mut *ptr::addr_of_mut!(SCRATCH);
    let mut len = 0;
    let mut eof = false;
    for _ in 0..32 {
        let ask = (file.len() - len).min(4096);
        if ask == 0 { break; }
        let n = platform::fs_read(fd, file.as_mut_ptr().add(len).cast(), ask as u32);
        if n <= 0 || n as usize > ask {
            eof = n == 0;
            break;
        }
        len += n as usize;
    }
    platform::fs_close(fd) == 0 && eof && watch_indexed::decode(&file[..len], w, h, payload)
}

#[cfg(not(chaos_p65))]
unsafe fn read_indexed(path: &[u8], w: u8, h: u8, payload: &mut [u8]) -> bool {
    let fd = platform::fs_open(path.as_ptr(), platform::O_RDONLY, 0);
    if fd < 0 {
        return false;
    }
    let mut header = [0u8; 12];
    let mut extra = 0u8;
    let read = |out: &mut [u8]| {
        let mut pos = 0;
        for _ in 0..16 {
            let ask = (out.len() - pos).min(4096);
            let n = platform::fs_read(fd, out.as_mut_ptr().add(pos).cast(), ask as u32);
            if n <= 0 || n as usize > ask {
                return false;
            }
            pos += n as usize;
            if pos == out.len() {
                return true;
            }
        }
        false
    };
    let valid = read(&mut header)
        && header == [25, 10, 0, 0, w, 0, h, 0, w, 0, 0, 0]
        && read(payload)
        && platform::fs_read(fd, ptr::addr_of_mut!(extra).cast(), 1) == 0;
    if platform::fs_close(fd) != 0 || !valid {
        return false;
    }
    true
}
