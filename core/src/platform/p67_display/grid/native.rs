// SPDX-License-Identifier: Apache-2.0
// Original Chaos authors, reused by permission. WenHuaYiYang/Chaos-Module
// b2dcd6b9315552d5becce52a2181cc322f8f9a51 supervisor/src/fw_api/honeycomb.rs (per-instance LVGL layout adapter)
//! Exact P67 native grid. All callback addresses installed into LVGL belong
//! to Core. A stopped Cube never leaves its model registered with LVGL.
use super::{geometry, Frame, Point, MAX_ICONS};
use crate::{generated_symbols::SYMBOLS, platform};
use core::{
    mem::transmute,
    ptr::{addr_of, write_volatile},
};
#[cfg(chaos_p65)]
#[path = "watch_native.rs"]
mod watch;
#[cfg(chaos_p65)]
pub(super) use watch::{
    begin_frame, curves_ready, launcher, place, refresh_native, stop_return_animations,
};

const HEIGHT: i32 = crate::ui::SCREEN_H;
const LV_OBJ_FLAG_CLICKABLE: u32 = 2;
const LV_OBJ_FLAG_SCROLLABLE: u32 = 0x10;
const LV_OBJ_FLAG_SCROLL_CHAIN: u32 = 0x300;
const LV_OBJ_FLAG_GESTURE_BUBBLE: u32 = 0x8000;
fn safe_ptr(p: u32) -> bool {
    super::super::data_range(p as usize, 32)
}
unsafe fn obj_child_count(p: u32) -> i32 {
    let count: unsafe extern "C" fn(u32) -> i32 = transmute(SYMBOLS.child_count);
    count(p)
}
unsafe fn obj_get_child(p: u32, i: u32) -> u32 {
    let get: unsafe extern "C" fn(u32, u32) -> u32 = transmute(SYMBOLS.child_at);
    get(p, i)
}
unsafe fn obj_is_child_of(p: u32, c: u32) -> bool {
    if !safe_ptr(p) || !safe_ptr(c) {
        return false;
    }
    let n = obj_child_count(p);
    (0..=512).contains(&n) && (0..n as u32).any(|i| obj_get_child(p, i) == c)
}
unsafe fn obj_add_event(p: u32, cb: u32, code: u32, ud: u32) -> u32 {
    platform::lv_obj_add_event_cb(p as _, cb as _, code, ud as _);
    descriptor(p, cb)
}
unsafe fn obj_add_flag(p: u32, f: u32) {
    platform::lvx_object_add_flag(p as _, f)
}
unsafe fn obj_clear_flag(p: u32, f: u32) {
    platform::lv_obj_clear_flag(p as _, f)
}
unsafe fn obj_invalidate(p: u32) {
    let invalidate: unsafe extern "C" fn(u32) = transmute(SYMBOLS.grid_invalidate);
    invalidate(p);
}
pub(crate) unsafe fn matches_grid(grid: u32) -> bool {
    if !super::super::data_range(grid as usize, geometry::SIZE) {
        return false;
    }
    let class = word(grid, 0);
    (class == SYMBOLS.launcher_grid_class as u32 || (class == class_address() && grid == OWNER))
        && word(SYMBOLS.launcher_grid_class as u32, 4) == SYMBOLS.launcher_grid_ctor as u32
        && word(SYMBOLS.launcher_grid_class as u32, 8) == SYMBOLS.launcher_grid_dtor as u32
        && word(SYMBOLS.launcher_grid_class as u32, 12) == SYMBOLS.launcher_grid_event as u32
}
// lv_obj_class_t: base, constructor, destructor, event, user_data, name,
// width, height, packed instance size/flags. Copy all 36 bytes, deriving from
// the ORIGINAL class so firmware type checks and base destructor traversal work.
static mut CLASS: [u32; 9] = [0; 9];
static mut OWNER: u32 = 0;
static mut FLAGS: u32 = 0;
static mut BUTTON: u32 = 0;
static mut BUTTON_FLAGS: u32 = 0;
#[cfg(not(chaos_p65))]
static mut LAYOUT_ID: u32 = 0;
#[cfg(not(chaos_p65))]
static mut ORIGINAL_LAYOUT: u32 = 0;
#[cfg(not(chaos_p65))]
static mut MOTION_PARENT: u32 = 0;
#[cfg(not(chaos_p65))]
static mut WATCH_GRID: u32 = 0;
unsafe fn class_address() -> u32 {
    addr_of!(CLASS) as u32
}
unsafe fn word(object: u32, offset: u32) -> u32 {
    core::ptr::read_volatile((object + offset) as *const u32)
}
unsafe fn write(object: u32, offset: u32, value: u32) {
    write_volatile((object + offset) as *mut u32, value);
}

/// Resolve through the live parent's child table BEFORE dereferencing grid.
/// The subclass destructor invalidates OWNER before the native object is freed.
#[cfg(not(chaos_p65))]
pub(super) unsafe fn launcher() -> u32 {
    if super::super::launcher_root().is_null() {
        return 0;
    }
    let grid = word(SYMBOLS.launcher_grid_slot as u32, 0);
    grid
}

pub(crate) unsafe fn mode(grid: u32) -> u32 {
    word(grid, geometry::MODE)
}

pub(crate) unsafe fn style_button(grid: u32) -> u32 {
    word(grid, geometry::BUTTON)
}

pub(super) unsafe fn supported(grid: u32) -> bool {
    // 0x10000 is the native edit state. Never take ownership while sorting.
    #[cfg(chaos_p65)]
    if mode(grid) != 1 || !watch::ready(grid) {
        return false;
    }
    matches!(mode(grid), 1 | 2)
        && word(SYMBOLS.launcher_grid_class as u32, 4) == SYMBOLS.launcher_grid_ctor as u32
        && word(SYMBOLS.launcher_grid_class as u32, 8) == SYMBOLS.launcher_grid_dtor as u32
        && word(SYMBOLS.launcher_grid_class as u32, 12) == SYMBOLS.launcher_grid_event as u32
}

pub(super) unsafe fn visible(grid: u32) -> bool {
    // Stock root_pos_change_cb reads the launcher's absolute top at +0x20:
    // 0 is the open launcher, 480 is the watch-face/off-screen position.
    #[cfg(chaos_p65)]
    if parent(grid) != super::super::home::launcher_view() {
        return false;
    }
    let top = word(parent(grid), 0x20) as i32;
    top > -HEIGHT && top < HEIGHT && super::super::power() == 2
}

pub(super) unsafe fn entry_top(grid: u32) -> i32 {
    let root = parent(grid);
    #[cfg(chaos_p65)]
    if root != super::super::home::launcher_view() {
        // A parked grid has no launcher page to own the auxiliary control.
        return HEIGHT;
    }
    word(root, 0x20) as i32
}

/// Detect native entry/rebuild writes without repainting a stationary cloud.
/// Every pointer comes from the current child table; none is cached for reuse.
pub(super) unsafe fn revision(grid: u32) -> u32 {
    let n = obj_child_count(grid);
    if n < 0 || n as usize > MAX_ICONS + 8 {
        return 0;
    }
    let mut h = word(grid, geometry::SCROLL).wrapping_add(word(parent(grid), 0x20));
    // The RW6 parking container and launcher can both sit at y=0.
    #[cfg(chaos_p65)]
    {
        h ^= parent(grid);
    }
    if BUTTON != 0 && obj_is_child_of(parent(grid), BUTTON) {
        h = h.wrapping_mul(16777619) ^ word(BUTTON, 0x2c);
    }
    for i in 0..n as u32 {
        let child = obj_get_child(grid, i);
        if !safe_ptr(child) {
            return 0;
        }
        h = h.wrapping_mul(16777619) ^ child;
        for off in [0x1c, 0x20, 0x24, 0x28, 0x2c, 0x50, 0x54] {
            h = h.wrapping_mul(16777619) ^ word(child, off);
        }
        #[cfg(not(chaos_p65))]
        let ud = word(child, 0x18);
        #[cfg(not(chaos_p65))]
        if safe_ptr(ud) {
            for off in [0, 4, 8, 12] {
                h = h.wrapping_mul(16777619) ^ word(ud, off);
            }
        }
    }
    h
}

unsafe fn descriptor(icon: u32, callback: u32) -> u32 {
    let count: unsafe extern "C" fn(u32) -> u32 = transmute(SYMBOLS.obj_event_count);
    let get: unsafe extern "C" fn(u32, u32) -> u32 = transmute(SYMBOLS.obj_event_descriptor);
    let n = count(icon);
    if n > 32 {
        return 0;
    }
    for i in 0..n {
        let d = get(icon, i);
        if safe_ptr(d) && word(d, 0) == callback {
            return d;
        }
    }
    0
}

#[cfg(any(chaos_p67_v4, chaos_p65))]
pub(crate) unsafe fn app_id(icon: u32) -> u32 {
    // The editor ghost and layout button are not applications. Only accept
    // SHORT_CLICKED or the temporarily parked filter while the grid owns it.
    if !safe_ptr(icon) {
        return 0;
    }
    let event = descriptor(icon, SYMBOLS.launcher_icon_click as u32);
    if event == 0 || !matches!(word(event, 8), 4 | 0x7fff) {
        return 0;
    }
    word(event, 4) & 0xffff
}

#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
pub(crate) unsafe fn app_id(icon: u32) -> u32 {
    let lookup: unsafe extern "C" fn(u32) -> u32 = transmute(SYMBOLS.theme_app_id);
    lookup(icon)
}

#[cfg(not(chaos_p65))]
pub(super) unsafe fn motion_parent(grid: u32) -> u32 {
    // In the home launcher the stock observer is on root.parent.parent, with
    // root.parent as user data (create_main: 0x45826C..0x458284). Other native
    // contexts can reparent the tree. Find the existing callback identity.
    let mut object = parent(grid);

    let mut observer = 0;
    for _ in 0..12 {
        if !safe_ptr(object) {
            break;
        }
        if position_callback(object) {
            return object;
        }
        if observer == 0 && descriptor(object, super::entry_event as *const () as u32) != 0 {
            observer = object;
        }
        object = parent(object);
    }
    // A surviving observer on an old ancestor must not hide a native callback
    // newly registered farther up the chain during a rebuild.
    observer
}

#[cfg(not(chaos_p65))]
unsafe fn ancestor_of_grid(grid: u32, ancestor: u32) -> bool {
    let mut object = parent(grid);
    for _ in 0..12 {
        if !safe_ptr(object) {
            return false;
        }
        if object == ancestor {
            return true;
        }
        object = parent(object);
    }
    false
}

/// Watch before the native grid has populated or selected a supported mode.
/// Recheck the live chain so native rebuilds/rebindings cannot remove the hook
/// permanently while our layout remains attached.
#[cfg(not(chaos_p65))]
pub(super) unsafe fn watch_entry(grid: u32) -> bool {
    let next = motion_parent(grid);
    if WATCH_GRID != grid || MOTION_PARENT != next {
        remove_watch();
        WATCH_GRID = grid;
        MOTION_PARENT = next;
    }
    if next == 0 {
        return true; // Native construction may register its callback later.
    }
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    {
        let original = descriptor(next, SYMBOLS.launcher_position_event as u32);
        if original != 0 {
            write(original, 0, entry_dispatch as *const () as u32);
        }
    }
    let cb = super::entry_event as *const () as u32;
    descriptor(next, cb) != 0 || obj_add_event(next, cb, 0, 0) != 0
}

#[cfg(not(chaos_p65))]
pub(super) unsafe fn stop_watch() {
    // The layout and live scene share one instance descriptor. Releasing
    // either client must not break a surviving live background.
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    if WATCH_GRID != 0 && launcher() == WATCH_GRID && super::live::uses(WATCH_GRID) {
        return;
    }
    remove_watch();
}

#[cfg(not(chaos_p65))]
unsafe fn remove_watch() {
    let grid = WATCH_GRID;
    if grid != 0 && launcher() == grid {
        #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
        unhook_position(grid);
        if MOTION_PARENT != 0 && ancestor_of_grid(grid, MOTION_PARENT) {
            let remove: unsafe extern "C" fn(u32, u32) -> u32 =
                transmute(SYMBOLS.obj_remove_event_callback);
            remove(MOTION_PARENT, super::entry_event as *const () as u32);
        }
    }
    MOTION_PARENT = 0;
    WATCH_GRID = 0;
}

// The v4 native callback owns scroll-end and panel bookkeeping. There is no
// legacy screenshot handoff, so observe it without replacing its descriptor.
#[cfg(not(chaos_p65))]
unsafe fn position_callback(obj: u32) -> bool {
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    if descriptor(obj, entry_dispatch as *const () as u32) != 0 {
        return true;
    }
    descriptor(obj, SYMBOLS.launcher_position_event as u32) != 0
}

// .043 0x0C515444 skips individual animated icons even after the
// grid-wide pending counter reaches zero. Do not mix two curve sets.
#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
pub(super) unsafe fn curves_ready(grid: u32) -> bool {
    if grid == 0
        || !matches_grid(grid)
        || !supported(grid)
        || word(grid, geometry::PENDING) != 0
        || !super::super::home::launcher_still()
    {
        return false;
    }
    let count = obj_child_count(grid);
    if !(0..=MAX_ICONS as i32 + 8).contains(&count) {
        return false;
    }
    for i in 0..count as u32 {
        let icon = obj_get_child(grid, i);
        if !super::super::data_range(icon as usize, 48) || parent(icon) != grid {
            return false;
        }
        if word(icon, 0x2c) & 0x40000 != 0 {
            continue;
        }
        let data = word(icon, 0x18);
        if !safe_ptr(data) || ((data + 0x13) as *const u8).read_volatile() != 0 {
            return false;
        }
    }
    true
}

/// Rebind the native layout and recompute current icon geometry after RW table
/// changes, even if no scroll arrives. Never refresh the honeycomb subclass.
#[cfg(not(chaos_p65))]
pub(super) unsafe fn refresh_native(grid: u32) -> bool {
    if launcher() != grid || !supported(grid) || word(grid, 0) != SYMBOLS.launcher_grid_class as u32
    {
        return false;
    }
    if word(grid, geometry::PENDING) != 0 || !super::super::home::launcher_still() {
        return false;
    }
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    if !clear_snapshot(grid) {
        return false;
    }
    let get: unsafe extern "C" fn(u32, u32, u32) -> u32 = transmute(SYMBOLS.obj_get_style_value);
    let set: unsafe extern "C" fn(u32, u32) = transmute(SYMBOLS.obj_set_layout);
    let layout = get(grid, 0, 0x16);
    set(grid, layout);
    let refresh: unsafe extern "C" fn(u32) = transmute(SYMBOLS.launcher_grid_refresh);
    refresh(grid);
    commit_rects(grid);
    obj_invalidate(grid);
    true
}

/// No registry pointers or icon source buffers are retained or duplicated.
/// Match the native app callback, excluding the editor ghost and layout button.
pub(super) unsafe fn icons(grid: u32, out: &mut [u32; MAX_ICONS]) -> usize {
    let n = obj_child_count(grid);
    if n < 0 || n as usize > MAX_ICONS + 8 {
        return 0;
    }
    let mut used = 0;
    for i in 0..n as u32 {
        let icon = obj_get_child(grid, i);
        if safe_ptr(icon) && descriptor(icon, SYMBOLS.launcher_icon_click as u32) != 0 {
            if used == MAX_ICONS {
                return 0;
            } // never show a truncated launcher
            out[used] = icon;
            used += 1;
        }
    }
    used
}

pub(super) unsafe fn attach(grid: u32, icons: &[u32]) -> bool {
    #[cfg(not(chaos_p65))]
    if LAYOUT_ID == 0 {
        let register: unsafe extern "C" fn(u32, u32) -> u32 = transmute(SYMBOLS.layout_register);
        let id = register(super::layout_event as *const () as u32, 0);
        if id == 0 || id > 255 {
            return false;
        }
        LAYOUT_ID = id;
    }
    #[cfg(not(chaos_p65))]
    {
        let get_style: unsafe extern "C" fn(u32, u32, u32) -> u32 =
            transmute(SYMBOLS.obj_get_style_value);
        ORIGINAL_LAYOUT = get_style(grid, 0, 0x16);
    }
    for i in 0..9 {
        write(
            class_address(),
            i * 4,
            word(SYMBOLS.launcher_grid_class as u32, i * 4),
        );
    }
    write(class_address(), 0, SYMBOLS.launcher_grid_class as u32);
    write(class_address(), 4, 0);
    write(class_address(), 8, destroyed as *const () as u32);
    write(class_address(), 12, super::class_event as *const () as u32);
    OWNER = grid;
    FLAGS = word(grid, 0x2c);
    BUTTON = style_button(grid);
    // The style button is a sibling. Validate it against the live parent.
    if !safe_ptr(BUTTON) || !obj_is_child_of(parent(grid), BUTTON) {
        BUTTON = 0;
    }
    if BUTTON != 0 {
        BUTTON_FLAGS = word(BUTTON, 0x2c);
        if BUTTON_FLAGS & 1 == 0 {
            obj_add_flag(BUTTON, 1);
        }
    }
    let del: unsafe extern "C" fn(u32, u32) -> u32 = transmute(SYMBOLS.animation_delete);
    del(grid, 0); // stop the native one-axis entry/fling writer before taking over
    write(grid, 0, class_address());
    obj_clear_flag(
        grid,
        LV_OBJ_FLAG_SCROLLABLE | LV_OBJ_FLAG_SCROLL_CHAIN | LV_OBJ_FLAG_GESTURE_BUBBLE,
    );
    obj_add_flag(grid, LV_OBJ_FLAG_CLICKABLE);
    if !hook_icons(icons) {
        detach(grid, icons);
        return false;
    }
    #[cfg(not(chaos_p65))]
    {
        // The band needs its own layout callback. The watch instead reads
        // native position and size properties during its stock layout pass.
        let set_layout: unsafe extern "C" fn(u32, u32) = transmute(SYMBOLS.obj_set_layout);
        set_layout(grid, LAYOUT_ID);
        if !watch_entry(grid) {
            detach(grid, icons);
            return false;
        }
    }
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    if !clear_snapshot(grid) {
        detach(grid, icons);
        return false;
    }
    true
}

/// In the native position slot, prepare begin BEFORE capture. Keep native
/// SCROLL_END bookkeeping and its user data/filter unchanged.
#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
pub(super) unsafe extern "C" fn entry_dispatch(event: u32) {
    if super::before_scroll(event) == 0 {
        let original: unsafe extern "C" fn(u32) = transmute(SYMBOLS.launcher_position_event);
        original(event);
    }
}

#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
pub(super) unsafe fn clear_snapshot(grid: u32) -> bool {
    let image = word(SYMBOLS.launcher_snapshot_slot as u32, 0);
    if image == 0 {
        return true;
    }
    let page = parent(parent(grid));
    if !safe_ptr(image) || !safe_ptr(page) || !obj_is_child_of(page, image) {
        return false;
    }
    // Native image DELETE callback frees its bitmap, clears this slot and
    // reveals the live root. Never free its private pixel buffer ourselves.
    platform::lvx_object_delete(image as _);
    word(SYMBOLS.launcher_snapshot_slot as u32, 0) == 0
}

#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
pub(super) unsafe fn position_bound(grid: u32) -> bool {
    if WATCH_GRID != grid || !safe_ptr(MOTION_PARENT) || !ancestor_of_grid(grid, MOTION_PARENT) {
        return false;
    }
    let cb = descriptor(MOTION_PARENT, entry_dispatch as *const () as u32);
    cb != 0 && word(cb, 4) == parent(parent(grid)) && matches!(word(cb, 8), 0 | 9)
}

#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
pub(super) unsafe fn is_position_begin(grid: u32, event: u32) -> bool {
    position_bound(grid)
        && word(event, 0) == MOTION_PARENT
        && word(event, 4) == MOTION_PARENT
        && word(event, 12) == parent(parent(grid))
        && word(SYMBOLS.launcher_snapshot_slot as u32, 0) == 0
}

#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
pub(super) unsafe fn begin_transition(grid: u32, event: u32, live: bool) -> bool {
    let page = word(event, 12); // same user data as root_pos_change_cb
    if !safe_ptr(page) || page != parent(parent(grid)) {
        return false;
    }
    let y = word(page, 0x20) as i32;
    if y > HEIGHT {
        return false;
    }
    core::ptr::write_volatile(SYMBOLS.launcher_transition_slot as u32 as *mut u8, 1);
    if y == 0 {
        // The exact native close call updates the input bit and companion
        // byte. With (0, 0) it does not reflow the prepared cloud.
        let close: unsafe extern "C" fn(u32, u32, u32) = transmute(SYMBOLS.launcher_close_input);
        close(grid, 0, 0);
    }
    // Keep the native bitmap animation, capturing the prepared honeycomb.
    // Calling the original position handler here would first reset to stock.
    if !live && (y == 0 || y == HEIGHT) {
        let capture: unsafe extern "C" fn(u32) = transmute(SYMBOLS.launcher_create_snapshot);
        capture(page);
    }
    true
}

// The six recent images sit behind the application grid. They have no click
// callback, no user data from the launcher, and are not children of its
// geometry-managed grid. Only native images from THIS draw may supply art.
#[cfg(not(any(chaos_p65, chaos_p67_v4)))]
mod outgoing {
    use super::super::super::home;
    use super::*;
    const SLOTS: usize = 6;
    static mut VIEWS: [u32; SLOTS] = [0; SLOTS];
    static mut ACTIVE: bool = false;
    // Numeric source identity only. Never dereference a remembered address.
    static mut PREPARED: [u32; SLOTS] = [0; SLOTS];
    unsafe extern "C" fn deleting(event: u32) {
        let obj = current_target(event);
        for p in &mut *core::ptr::addr_of_mut!(VIEWS) {
            if *p == obj {
                *p = 0;
            }
        }
    }
    unsafe fn owned(grid: u32, obj: u32) -> bool {
        if obj == 0 || !obj_is_child_of(parent(grid), obj) {
            return false;
        }
        let d = descriptor(obj, deleting as *const () as u32);
        d != 0 && word(d, 4) == grid
    }
    pub(super) unsafe fn clear(grid: u32) {
        ACTIVE = false;
        PREPARED = [0; SLOTS];
        for i in 0..SLOTS {
            let obj = VIEWS[i];
            VIEWS[i] = 0;
            if owned(grid, obj) {
                platform::lvx_object_delete(obj as _);
            }
        }
    }
    unsafe fn make(grid: u32, src: u32) -> u32 {
        let page = parent(grid);
        let n = obj_child_count(page);
        if !(1..=512).contains(&n) {
            return 0;
        }
        let Some(at) = (0..n as u32).find(|&j| obj_get_child(page, j) == grid) else {
            return 0;
        };
        let obj = (crate::components::image_backend().create)(page as _, src as _) as u32;
        if obj == 0 {
            return 0;
        }
        obj_add_flag(obj, 1 | (1 << 18));
        if obj_add_event(obj, deleting as *const () as u32, DELETE, grid) == 0 {
            platform::lvx_object_delete(obj as _);
            return 0;
        }
        let order: unsafe extern "C" fn(u32, i32) = transmute(SYMBOLS.child_move);
        order(obj, at as i32);
        obj
    }
    pub(super) unsafe fn draw(grid: u32, icons: &[u32], requested: bool, warm: bool) {
        if !requested && !warm && !ACTIVE {
            return;
        }
        let first = !ACTIVE;
        ACTIVE = requested;
        for slot in 0..SLOTS {
            let mut obj = VIEWS[slot];
            if obj != 0 && !owned(grid, obj) {
                VIEWS[slot] = 0;
                obj = 0;
            }
            let mut f = Frame::default();
            let idx = if requested || warm {
                super::super::send(18, slot, warm as i32, 0, &mut f)
            } else {
                0
            };
            let item = icons.get(idx.wrapping_sub(1) as usize).copied();
            let src = item.and_then(|p| home::notice_source(p)).unwrap_or(0);
            if warm && src != 0 {
                if obj == 0 {
                    obj = make(grid, src);
                    VIEWS[slot] = obj;
                } else {
                    if word(obj, 0x2c) & 1 == 0 {
                        obj_add_flag(obj, 1);
                    }
                    if PREPARED[slot] != src {
                        platform::lv_image_set_src(obj as _, src as _);
                    }
                }
                PREPARED[slot] = if obj == 0 { 0 } else { src };
                continue;
            }
            if src == 0
                || !(1..=255).contains(&f.visible)
                || !(4..=160).contains(&f.diameter)
                || f.x.unsigned_abs() > 512
                || f.y.unsigned_abs() > 640
            {
                if obj != 0 && word(obj, 0x2c) & 1 == 0 {
                    obj_add_flag(obj, 1);
                }
                continue;
            }
            if obj == 0 {
                obj = make(grid, src);
                if obj == 0 {
                    continue;
                }
                VIEWS[slot] = obj;
            } else if PREPARED[slot] != src {
                platform::lv_image_set_src(obj as _, src as _);
            }
            PREPARED[slot] = src;
            let w = word(obj, 0x44);
            if !(1..=512).contains(&w) {
                obj_add_flag(obj, 1);
                continue;
            }
            let zoom = (f.diameter as u32 * 256).div_ceil(w).clamp(1, 512);
            if first || word(obj, 0x2c) & 1 != 0 || word(obj, 0x50) != zoom {
                super::super::super::scale_corner(obj as _, zoom as i32);
            }
            platform::lvx_object_align(
                obj as _,
                platform::LV_ALIGN_TOP_LEFT,
                f.x - f.diameter / 2,
                f.y - f.diameter / 2,
            );
            home::set(obj, 95, f.visible);
            if word(obj, 0x2c) & 1 != 0 {
                obj_clear_flag(obj, 1);
            }
        }
    }
}
#[cfg(not(any(chaos_p65, chaos_p67_v4)))]
pub(super) unsafe fn outgoing_frame(grid: u32, icons: &[u32], requested: bool, warm: bool) {
    outgoing::draw(grid, icons, requested, warm);
}

// The native grid commit assumes every child has an icon geometry block.
// Keep the passive key alongside it, with a delete observer on the grid.
static mut KEY: Option<chaos_ui::LauncherKey> = None;
// DELETE is translated by every target. An inert 0x7fff subscription is
// rejected on RW6 and v4, and cannot track destruction of the page sibling.
const DELETE: u32 = 36;
unsafe extern "C" fn key_deleting(event: u32) {
    let root = current_target(event);
    let slot = &mut *core::ptr::addr_of_mut!(KEY);
    if slot.as_ref().is_some_and(|key| key.root as u32 == root) {
        *slot = None;
        super::RENDER_PENDING = true;
    }
    crate::motion::forget_tree(root as _);
}
unsafe extern "C" fn grid_deleting(event: u32) {
    let grid = current_target(event);
    if grid == OWNER {
        drop_key(grid);
    }
}
unsafe fn owns_key(grid: u32, root: u32) -> bool {
    if !obj_is_child_of(parent(grid), root) {
        return false;
    }
    let d = descriptor(root, key_deleting as *const () as u32);
    d != 0 && word(d, 4) == grid
}
unsafe fn drop_key(grid: u32) {
    #[cfg(not(any(chaos_p65, chaos_p67_v4)))]
    outgoing::clear(grid);
    if let Some(key) = (&mut *core::ptr::addr_of_mut!(KEY)).take() {
        if owns_key(grid, key.root as u32) {
            platform::lvx_object_delete(key.root);
        }
    }
}
pub(super) unsafe fn key_frame(grid: u32, frame: Frame) -> bool {
    let b = crate::components::backend();
    let slot = &mut *core::ptr::addr_of_mut!(KEY);
    if let Some(key) = slot.as_ref() {
        if !owns_key(grid, key.root as u32) {
            *slot = None;
        }
    }
    if slot.is_none() && frame.visible != 0 {
        let cb = grid_deleting as *const () as u32;
        if descriptor(grid, cb) == 0 && obj_add_event(grid, cb, DELETE, 0) == 0 {
            return false;
        }
        let Some(key) =
            chaos_ui::LauncherKey::create(&b, parent(grid) as _, platform::lvx_object_delete)
        else {
            return false;
        };
        if obj_add_event(
            key.root as u32,
            key_deleting as *const () as u32,
            DELETE,
            grid,
        ) == 0
        {
            platform::lvx_object_delete(key.root);
            return false;
        }
        *slot = Some(key);
    }
    if let Some(key) = slot.as_mut() {
        key.place(
            &b,
            frame.x,
            frame.y,
            if frame.visible == 0 {
                0
            } else {
                frame.diameter
            },
        );
    }
    true
}

unsafe fn hide_button() {
    if BUTTON != 0 && obj_is_child_of(parent(OWNER), BUTTON) && word(BUTTON, 0x2c) & 1 == 0 {
        obj_add_flag(BUTTON, 1);
    }
}

// Mode 2 has a hidden text source and a visible image of the same caption.
// Mark only the native image we hid. The marker follows its lifetime through
// reordering and destruction without retaining a child pointer in the host.
#[cfg(not(chaos_p65))]
unsafe extern "C" fn caption_marker(_event: u32) {}

#[cfg(not(chaos_p65))]
unsafe fn caption_visibility(icon: u32, restore: bool) -> bool {
    if !super::ICON_ONLY || obj_child_count(icon) != 2 {
        return true;
    }
    let image = obj_get_child(icon, 1);
    if !safe_ptr(image) || parent(image) != icon || word(image, 0) != SYMBOLS.home_img_class as u32
    {
        return true;
    }
    let marker = caption_marker as *const () as u32;
    if restore {
        let d = descriptor(image, marker);
        if d != 0 && word(d, 4) == icon {
            let remove: unsafe extern "C" fn(u32, u32) -> u32 =
                transmute(SYMBOLS.obj_remove_event_callback);
            remove(image, marker);
            if word(image, 0x2c) & 1 != 0 {
                obj_clear_flag(image, 1);
            }
        }
        return true;
    }
    if mode(OWNER) != 2 || word(image, 0x2c) & 1 != 0 {
        return true;
    }
    let source = obj_get_child(icon, 0);
    if !safe_ptr(source)
        || parent(source) != icon
        || word(source, 0x2c) & 1 == 0
        || !(0x1c..=0x28)
            .step_by(4)
            .all(|off| word(source, off) == word(image, off))
    {
        return true;
    }
    if descriptor(image, marker) == 0 && obj_add_event(image, marker, 0x7fff, icon) == 0 {
        return false;
    }
    obj_add_flag(image, 1);
    word(image, 0x2c) & 1 != 0
}

pub(super) unsafe fn hook_icons(icons: &[u32]) -> bool {
    hide_button();
    let cb = super::click_event as *const () as u32;
    for &icon in icons {
        let d = descriptor(icon, SYMBOLS.launcher_icon_click as u32);
        if d == 0 || !matches!(word(d, 8), 4 | 0x7fff) {
            return false;
        }
        if descriptor(icon, cb) == 0 && obj_add_event(icon, cb, 4, word(d, 4)) == 0 {
            return false;
        }
        // Preserve the ORIGINAL callback identity and app_id: firmware's
        // launcher_page_get_icon_appid scans for that callback regardless of
        // filter. Temporarily disarm only its dispatch filter, and route actual
        // SHORT_CLICKED through the extra instance descriptor with the SAME id.
        let d = descriptor(icon, SYMBOLS.launcher_icon_click as u32);
        if d == 0 {
            return false;
        }
        write(d, 8, 0x7fff);
        #[cfg(not(chaos_p65))]
        if !caption_visibility(icon, false) {
            return false;
        }
    }
    true
}

pub(super) unsafe fn detach(grid: u32, icons: &[u32]) {
    release(grid, icons, true);
}

pub(super) unsafe fn detach_for_edit(grid: u32, icons: &[u32]) {
    release(grid, icons, false);
}

#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
unsafe fn unhook_position(grid: u32) {
    if MOTION_PARENT != 0 && ancestor_of_grid(grid, MOTION_PARENT) {
        let d = descriptor(MOTION_PARENT, entry_dispatch as *const () as u32);
        if d != 0 {
            write(d, 0, SYMBOLS.launcher_position_event as u32);
        }
    }
}

unsafe fn release(grid: u32, icons: &[u32], refresh: bool) {
    if OWNER != grid {
        return;
    }
    let remove: unsafe extern "C" fn(u32, u32) -> u32 =
        transmute(SYMBOLS.obj_remove_event_callback);
    #[cfg(not(chaos_p65))]
    stop_watch();
    drop_key(grid);
    remove(grid, grid_deleting as *const () as u32);
    let restore_icon = |icon: u32| {
        #[cfg(not(chaos_p65))]
        caption_visibility(icon, true);
        let d = descriptor(icon, SYMBOLS.launcher_icon_click as u32);
        if d != 0 && word(d, 8) == 0x7fff {
            write(d, 8, 4);
        }
        remove(icon, super::click_event as *const () as u32);
    };
    for &icon in icons {
        restore_icon(icon);
    }
    if icons.is_empty() {
        // The list may have grown beyond our display cap since attach. Recover
        // current descriptors too, without dereferencing any old icon handle.
        let n = obj_child_count(grid).clamp(0, 512);
        for i in 0..n as u32 {
            let icon = obj_get_child(grid, i);
            if safe_ptr(icon) {
                restore_icon(icon);
            }
        }
    }
    // Restore only fields still owned by us. No other module's class is replaced.
    #[cfg(not(chaos_p65))]
    {
        let set_layout: unsafe extern "C" fn(u32, u32) = transmute(SYMBOLS.obj_set_layout);
        set_layout(grid, ORIGINAL_LAYOUT);
    }
    if word(grid, 0) == class_address() {
        write(grid, 0, SYMBOLS.launcher_grid_class as u32);
    }
    let mask = LV_OBJ_FLAG_SCROLLABLE
        | LV_OBJ_FLAG_GESTURE_BUBBLE
        | LV_OBJ_FLAG_CLICKABLE
        | if mode(grid) < 0x10000 {
            LV_OBJ_FLAG_SCROLL_CHAIN
        } else {
            0
        };
    write(grid, 0x2c, (word(grid, 0x2c) & !mask) | (FLAGS & mask));
    if BUTTON != 0 && obj_is_child_of(parent(grid), BUTTON) {
        write(BUTTON, 0x2c, (word(BUTTON, 0x2c) & !1) | (BUTTON_FLAGS & 1));
    }
    OWNER = 0;
    BUTTON = 0;
    if refresh {
        #[cfg(chaos_p65)]
        watch::restore_layout(grid);
        #[cfg(not(chaos_p65))]
        {
            let refresh: unsafe extern "C" fn(u32) = transmute(SYMBOLS.launcher_grid_refresh);
            refresh(grid);
        }
    }
}

unsafe extern "C" fn destroyed(_class: u32, object: u32) {
    if OWNER == object {
        #[cfg(not(chaos_p65))]
        {
            stop_watch();
            MOTION_PARENT = 0;
            WATCH_GRID = 0;
        }
        OWNER = 0;
        BUTTON = 0;
        super::destroyed(object);
    }
    // LVGL walks the base chain itself; the native destructor must run ONCE.
}

pub(super) unsafe fn base_event(event: u32) {
    let f: unsafe extern "C" fn(u32, u32) -> u32 = transmute(SYMBOLS.obj_event_base);
    // Skip the native one-axis grid handler; preserve its generic base visuals.
    f(SYMBOLS.launcher_grid_class as u32, event);
}

pub(super) unsafe fn current_target(event: u32) -> u32 {
    let f: unsafe extern "C" fn(u32) -> u32 = transmute(SYMBOLS.event_current_target);
    f(event)
}

pub(super) unsafe fn parent(object: u32) -> u32 {
    word(object, 4)
}

pub(super) unsafe fn native_event(event: u32) {
    let f: unsafe extern "C" fn(u32, u32) = transmute(SYMBOLS.launcher_grid_event);
    f(SYMBOLS.launcher_grid_class as u32, event);
}

pub(super) unsafe fn vector(event: u32) -> Point {
    let get: unsafe extern "C" fn(u32) -> u32 = transmute(SYMBOLS.event_input_device);
    let vect: unsafe extern "C" fn(u32, *mut Point) = transmute(SYMBOLS.input_device_vector);
    let mut p = Point::default();
    let dev = get(event);
    if safe_ptr(dev) {
        vect(dev, &mut p)
    }
    p
}

pub(super) unsafe fn point(event: u32) -> Point {
    let get: unsafe extern "C" fn(u32) -> u32 = transmute(SYMBOLS.event_input_device);
    let point: unsafe extern "C" fn(u32, *mut Point) = transmute(SYMBOLS.input_device_point);
    let mut p = Point::default();
    let dev = get(event);
    if safe_ptr(dev) {
        point(dev, &mut p)
    }
    p
}

#[cfg(not(chaos_p65))]
pub(super) unsafe fn entry_source(grid: u32, event: u32) -> bool {
    let target = current_target(event);
    if !safe_ptr(target) || !ancestor_of_grid(grid, target) {
        return false;
    }

    target == MOTION_PARENT || position_callback(target)
}

pub(super) unsafe fn pressed_icon(event: u32, grid: u32) -> bool {
    // LVGL event.original_target is +4 (current_target is +0). Native grid
    // events similarly accept an icon or a label whose parent is the icon.
    let mut icon = word(event, 4);
    if !safe_ptr(icon) || icon == grid {
        return false;
    }
    if parent(icon) != grid {
        icon = parent(icon);
    }
    safe_ptr(icon)
        && parent(icon) == grid
        && descriptor(icon, SYMBOLS.launcher_icon_click as u32) != 0
}

pub(super) unsafe fn navigation(grid: u32, event: u32, chain: u32) {
    #[cfg(chaos_p65)]
    let _ = event;
    let mask = LV_OBJ_FLAG_SCROLL_CHAIN | LV_OBJ_FLAG_GESTURE_BUBBLE;
    let old = word(grid, 0x2c);
    let next = chain
        | if chain != 0 {
            LV_OBJ_FLAG_GESTURE_BUBBLE
        } else {
            0
        };
    write(grid, 0x2c, (old & !mask) | next);
    #[cfg(not(chaos_p65))]
    if chain != 0 && old & LV_OBJ_FLAG_SCROLL_CHAIN == 0 {
        let get: unsafe extern "C" fn(u32) -> u32 = transmute(SYMBOLS.event_input_device);
        let input = get(event);
        if safe_ptr(input) {
            // The native scroll chooser (0x9FE70) adds the next pointer delta
            // to input+0x58/5C. Discard distance already consumed by the cloud,
            // so handing off at an edge cannot jump the parent by that distance.
            write(input, 0x58, 0);
            write(input, 0x5c, 0);
        }
    }
}

static mut TIMER: *mut core::ffi::c_void = core::ptr::null_mut();
unsafe extern "C" fn timer_event(_: *mut core::ffi::c_void) {
    super::animation_tick(0);
}
pub(super) unsafe fn frame_timer_active(active: bool) {
    if active && TIMER.is_null() {
        TIMER = platform::lv_timer_create(timer_event, 16, core::ptr::null_mut());
    } else if !active && !TIMER.is_null() {
        let old = TIMER;
        TIMER = core::ptr::null_mut();
        platform::lv_timer_del(old);
    }
}
pub(super) unsafe fn frame_timer_start() -> bool {
    !TIMER.is_null()
}
pub(super) unsafe fn launch(event: u32) {
    let f: unsafe extern "C" fn(u32) = transmute(SYMBOLS.launcher_icon_click);
    f(event); // original target, original app_id, original app-manager dispatch
}

/// Capture what is currently drawn, not user_data's already-final destination.
/// The native edit-return writer can still be halfway through its 200 ms move.
pub(super) unsafe fn current_frame(icon: u32) -> Option<Frame> {
    let grid = parent(icon);
    if !safe_ptr(grid) {
        return None;
    }
    let width = word(icon, if cfg!(chaos_p65) { 0x40 } else { 0x44 });
    let zoom = word(icon, if cfg!(chaos_p65) { 0x4c } else { 0x50 });
    if !(1..=512).contains(&width) || !(1..=1024).contains(&zoom) {
        return None;
    }
    let center = |low, high| {
        let a = word(icon, low) as i32;
        let b = word(icon, high) as i32;
        let sum = a.checked_add(b)?.checked_add(1)?;
        (sum / 2).checked_sub(word(grid, low) as i32)
    };
    let x = center(0x1c, 0x24)?;
    let y = center(0x20, 0x28)?;
    if x.unsigned_abs() > 8192 || y.unsigned_abs() > 8192 {
        return None;
    }
    Some(Frame {
        x: x as i32,
        y: y as i32,
        diameter: ((width * zoom) >> 8).max(1) as i32,
        visible: (word(icon, 0x2c) & 1 == 0) as u32,
    })
}

#[cfg(not(chaos_p65))]
pub(super) unsafe fn stop_return_animations(grid: u32, icons: &[u32]) {
    let del: unsafe extern "C" fn(u32, u32) -> u32 = transmute(SYMBOLS.animation_delete);
    // Mode-transition animations have icon vars but need not set ud+0x13.
    // Stop these once after capturing their current geometry, before reflow.
    for &icon in icons {
        del(icon, 0);
        let ud = word(icon, 0x18);
        if safe_ptr(ud) {
            core::ptr::write_volatile((ud + 0x13) as *mut u8, 0);
        }
    }
    write(grid, geometry::PENDING, 0);
}

#[cfg(not(chaos_p65))]
pub(super) unsafe fn begin_frame(grid: u32, icons: &[u32]) {
    hide_button();
    let del: unsafe extern "C" fn(u32, u32) -> u32 = transmute(SYMBOLS.animation_delete);
    // Grid entry/fling animation is cancelled once on attach. Do not walk the
    // global animation list again for every drag frame.
    for &icon in icons {
        let ud = word(icon, 0x18);
        if safe_ptr(ud) && core::ptr::read_volatile((ud + 0x13) as *const u8) != 0 {
            del(icon, 0);
            core::ptr::write_volatile((ud + 0x13) as *mut u8, 0);
        }
    }
    // Native per-icon entry/position animations gate the geometry commit. They
    // are cancelled above before clearing their pending counter.
    write(grid, geometry::PENDING, 0);
}

/// Safe inside the layout phase: only native rectangle writes, no dirty setter.
pub(super) unsafe fn commit_rects(grid: u32) {
    let commit: unsafe extern "C" fn(u32, u32) = transmute(SYMBOLS.launcher_commit_rects);
    commit(grid, 0);
}

/// UI timer only, after preparing transforms and visibility.
pub(super) unsafe fn present(grid: u32) {
    commit_rects(grid);
    // Match the stock renderer's final invalidation. Geometry writes alone do
    // not schedule pixels, especially when pan changes but zoom stays equal.
    obj_invalidate(grid);
}

#[cfg(not(chaos_p65))]
pub(super) unsafe fn place(icon: u32, f: Frame) -> bool {
    let ud = word(icon, 0x18);
    let grid = parent(icon);
    if !safe_ptr(ud) || !safe_ptr(grid) {
        return false;
    }
    if !f.valid() {
        return false;
    }
    if f.visible == 0 {
        if word(icon, 0x2c) & 1 == 0 {
            obj_add_flag(icon, 1);
        }
        return true;
    }
    let w = word(icon, 0x44);
    if !(1..=512).contains(&w) {
        return false;
    }
    // Preserve the captured integer diameter across a zoom -> pixels -> zoom
    // round trip; truncating twice can shrink the takeover frame by one pixel.
    let zoom = (f.diameter as u32 * 256).div_ceil(w).clamp(1, 512);
    let set: unsafe extern "C" fn(u32, u32) = transmute(SYMBOLS.image_set_zoom);
    if word(icon, 0x50) != zoom || word(icon, 0x54) != zoom {
        set(icon, zoom);
    }
    if !layout_rect(icon, f) {
        return false;
    }
    // In .043 this API dirties the parent even when HIDDEN was already clear.
    if word(icon, 0x2c) & 1 != 0 {
        obj_clear_flag(icon, 1);
    }
    true
}

/// Pure geometry source for the registered layout phase. Read the prepared
/// transform; never call setters here, even ones which appear to be no-ops.
#[cfg(not(chaos_p65))]
pub(super) unsafe fn layout_rect(icon: u32, f: Frame) -> bool {
    let ud = word(icon, 0x18);
    let grid = parent(icon);
    if !safe_ptr(ud) || !safe_ptr(grid) {
        return false;
    }
    if !f.valid() {
        return false;
    }
    if f.visible == 0 {
        return true;
    }
    let width = ((word(icon, 0x44).max(1) * word(icon, 0x50).max(1)) >> 8).max(1);
    let height = ((word(icon, 0x48).max(1) * word(icon, 0x54).max(1)) >> 8).max(1);
    // The launcher uses user_data->{x,y,w,h} as its geometry source. A generic
    // obj_align style is overwritten by that registered layout on the next pass.
    write(
        ud,
        0,
        (word(grid, 0x1c) as i32 + f.x - (width / 2) as i32) as u32,
    );
    write(
        ud,
        4,
        (word(grid, 0x20) as i32 + f.y - (height / 2) as i32) as u32,
    );
    write(ud, 8, width);
    write(ud, 12, height);
    true
}

/// Observe the coordinates AFTER the native layout commit. This catches the
/// reported failure on device instead of silently leaving a scale-only view.
pub(super) unsafe fn geometry_matches(icon: u32, f: Frame) -> bool {
    if !f.valid() {
        return false;
    }
    if f.visible == 0 {
        return true;
    }
    let grid = parent(icon);
    if !safe_ptr(grid) {
        return false;
    }
    let cx = (word(icon, 0x1c) as i32 + word(icon, 0x24) as i32 + 1) / 2;
    let cy = (word(icon, 0x20) as i32 + word(icon, 0x28) as i32 + 1) / 2;
    let dx = cx - (word(grid, 0x1c) as i32 + f.x);
    let dy = cy - (word(grid, 0x20) as i32 + f.y);
    dx.abs() <= 1 && dy.abs() <= 1
}
