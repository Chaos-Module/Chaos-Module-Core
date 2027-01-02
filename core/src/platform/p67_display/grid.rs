// SPDX-License-Identifier: Apache-2.0
// Original Chaos authors, reused by permission. WenHuaYiYang/Chaos-Module
// b2dcd6b9315552d5becce52a2181cc322f8f9a51 supervisor/src/honeycomb.rs (UI owner and native layout lifecycle)

//! Native object lifetime, transitions and input dispatch. Geometry and gesture
//! decisions come from the registered Cube. No native object pointers enter it.
#[cfg_attr(chaos_p65, path = "grid/watch_geometry.rs")]
mod geometry;
use geometry::WORDS;
#[cfg_attr(chaos_p65, path = "grid/live.rs")]
pub(crate) mod live;
#[cfg_attr(chaos_p65, path = "grid/native.rs")]
mod native;
use crate::{cube_runtime, platform};
use core::ptr;
use native as fw;
pub(super) use native::{app_id, matches_grid, mode, style_button};
const MAX_ICONS: usize = 128;
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: i32,
    y: i32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Frame {
    x: i32,
    y: i32,
    diameter: i32,
    visible: u32,
}
impl Frame {
    fn valid(self) -> bool {
        self.visible == 0
            || (self.visible == 1
                && self.x.unsigned_abs() <= 2048
                && self.y.unsigned_abs() <= 2048
                && (1..=1024).contains(&self.diameter))
    }
}
pub(crate) type Model = unsafe extern "C" fn(u32, u32, i32, i32, *mut Frame) -> u32;
static mut PROVIDER: u32 = 0;
static mut MODEL: Option<Model> = None;
#[cfg(not(chaos_p65))]
static mut ICON_ONLY: bool = false;
// Extended callbacks are opt-in. Only retain value identities, never native objects.
static mut CONTEXT: bool = false;
static mut APP_IDS: [u16; MAX_ICONS] = [0; MAX_ICONS];
static mut FOREGROUND: u32 = 0;
static mut CURVES: Option<[u32; WORDS]> = None;
// Pending changes own a copy. No Cube memory is borrowed across UI ticks.
#[cfg(not(chaos_p67_v4))]
static mut PENDING_CURVES: Option<Option<[u32; WORDS]>> = None;
static mut APPLIED_GRID: u32 = 0;
static mut APPLIED_MODE: u32 = 0;
static mut ORIGINAL: [u32; WORDS] = [0; WORDS];
static mut REFRESH: bool = false;

unsafe fn send(op: u32, n: usize, x: i32, y: i32, f: *mut Frame) -> u32 {
    if let Some(handler) = MODEL {
        handler(op, n as u32, x, y, f)
    } else {
        0
    }
}
unsafe fn control(op: u32) -> bool {
    send(op, 0, 0, 0, ptr::null_mut()) != 0
}
unsafe fn active() -> bool {
    (&*ptr::addr_of!(MODEL)).is_some()
}
unsafe fn moving() -> bool {
    control(7) || control(13)
}
unsafe fn now() -> u32 {
    platform::motion_milliseconds().unwrap_or(0)
}
unsafe fn view_frame(index: usize, count: usize) -> Frame {
    let mut f = Frame::default();
    send(9, index, count as i32, 0, &mut f);
    f
}
// A cancelled drag may have left a transient offset on screen. Legacy
// providers acknowledge cancellation with 1 and keep their last geometry.
unsafe fn cancel_input() {
    #[cfg(chaos_application_service)]
    {
        LAST_GRID_FRAME = None;
    }
    if send(4, 0, 0, 0, ptr::null_mut()) == 2 {
        RENDER_PENDING = true;
    }
}
// Only the 043 icon-only grids need a clock. Use monotonic time; RTC
// changes must not advance a fling. The first callback defaults to 16 ms.
#[cfg(chaos_application_service)]
static mut LAST_GRID_FRAME: Option<u32> = None;
#[cfg(chaos_application_service)]
unsafe fn frame_elapsed() -> i32 {
    if !ICON_ONLY || !control(7) {
        LAST_GRID_FRAME = None;
        return 0;
    }
    let stamp = platform::p67_proxy::monotonic_ms().map(|t| t as u32);
    let last = core::ptr::replace(core::ptr::addr_of_mut!(LAST_GRID_FRAME), stamp);
    match (last, stamp) {
        (Some(a), Some(b)) => b.wrapping_sub(a).clamp(1, 64) as i32,
        _ => 0,
    }
}
unsafe fn advance() -> bool {
    #[cfg(chaos_application_service)]
    let elapsed = frame_elapsed();
    #[cfg(not(chaos_application_service))]
    let elapsed = 0;
    let changed = send(6, COUNT, elapsed, 0, ptr::null_mut()) != 0;
    let returning = control(13) && send(14, now() as usize, 0, 0, ptr::null_mut()) != 0;
    changed || returning
}
unsafe fn finish_return() {
    if control(13) {
        control(12);
        RENDER_PENDING = true;
    }
}
// Camera op 0 also discards the user's pitch and zoom. Only reset the
// model when starting a new session, not when the native grid is rebuilt.
unsafe fn stop_motion() {
    #[cfg(not(any(chaos_p65, chaos_p67_v4)))]
    {
        PAINTED_FOR = (0, 0, 0);
    }
    cancel_input();
    control(12);
}
/// Absolute last painted edge, including visible title children. Only
/// shorten the extra space reserved by list mode or custom RW6 curves.
pub(super) unsafe fn content_end() -> Option<i32> {
    let grid = fw::launcher();
    if grid == 0 || (fw::mode(grid) != 3 && (&*ptr::addr_of!(CURVES)).is_none()) {
        return None;
    }
    let (_, base, _, _) = super::home::rect(grid);
    let mut apps = [0; MAX_ICONS];
    let n = fw::icons(grid, &mut apps);
    apps[..n]
        .iter()
        .filter_map(|&app| {
            let f = fw::current_frame(app)?;
            if !f.valid() || f.visible == 0 {
                return None;
            }
            let edge = base.checked_add(f.y)?.checked_add((f.diameter + 1) / 2)?;
            let mut bottom = edge;
            let count = super::home::count(app);
            if count <= 8 {
                for i in 0..count {
                    let item = super::home::child(app, i);
                    if item != 0 && super::home::flags(item) & 1 == 0 {
                        let (_, y, _, h) = super::home::rect(item);
                        if let Some(end) = y.checked_add(h).filter(|end| end.abs_diff(edge) < 480) {
                            bottom = bottom.max(end);
                        }
                    }
                }
            }
            Some(bottom)
        })
        .max()
}
unsafe fn curve_base(grid: u32) -> Option<(u32, *mut u32)> {
    if grid == 0 || !matches_grid(grid) {
        return None;
    }
    let mode = fw::mode(grid);
    let offset = geometry::table(mode)?;
    Some((mode, (grid + offset) as *mut u32))
}
// Never restore into a recreated object or over another provider's curves.
unsafe fn restore_curves() {
    let grid = fw::launcher();
    if grid != 0 && grid == APPLIED_GRID {
        if let Some(previous) = (&*ptr::addr_of!(CURVES)).as_ref() {
            let Some(offset) = geometry::table(APPLIED_MODE) else {
                return;
            };
            let base = (grid + offset) as *mut u32;
            if (0..WORDS).all(|i| ptr::read_volatile(base.add(i)) == previous[i]) {
                for i in 0..WORDS {
                    ptr::write_volatile(base.add(i), ORIGINAL[i]);
                }
                REFRESH = true;
            }
        }
    }
    APPLIED_GRID = 0;
    APPLIED_MODE = 0;
}
unsafe fn update_curves(grid: u32) {
    #[cfg(not(chaos_p67_v4))]
    {
        // Avoid a tree walk on steady-state polls. Only a new request, a
        // recreated grid or a stock table reset needs a geometry transaction.
        let pending = (&*ptr::addr_of!(PENDING_CURVES)).is_some();
        if !pending
            && !REFRESH
            && grid != 0
            && grid == APPLIED_GRID
            && fw::mode(grid) == APPLIED_MODE
        {
            if let (Some((_, base)), Some(active)) =
                (curve_base(grid), (&*ptr::addr_of!(CURVES)).as_ref())
            {
                if (0..WORDS).all(|i| ptr::read_volatile(base.add(i)) == active[i]) {
                    return;
                }
            }
        }
        if !fw::curves_ready(grid) {
            return;
        }
        if let Some(request) = (&mut *ptr::addr_of_mut!(PENDING_CURVES)).take() {
            restore_curves();
            CURVES = request;
        }
    }
    if let Some(next) = (&*ptr::addr_of!(CURVES)).as_ref() {
        let base = curve_base(grid);
        if APPLIED_GRID != grid || base.map(|b| b.0) != Some(APPLIED_MODE) {
            restore_curves();
        }
        if let Some((mode, base)) = base {
            let first = APPLIED_GRID == 0;
            if first {
                // Only claim a native grid, never pre-existing custom geometry.
                if !geometry::stock(mode, base) {
                    return;
                }
                for i in 0..WORDS {
                    ORIGINAL[i] = ptr::read_volatile(base.add(i));
                }
                APPLIED_GRID = grid;
                APPLIED_MODE = mode;
            }
            if first || (0..WORDS).any(|i| ptr::read_volatile(base.add(i)) != next[i]) {
                if !first && !(0..WORDS).all(|i| ptr::read_volatile(base.add(i)) == ORIGINAL[i]) {
                    return;
                }
                for i in 0..WORDS {
                    ptr::write_volatile(base.add(i), next[i]);
                }
                REFRESH = true;
            }
        }
    }
    if REFRESH && grid != 0 && fw::refresh_native(grid) {
        REFRESH = false;
    }
}
#[cfg(chaos_p65)]
pub(crate) unsafe extern "C" fn planes(
    owner: u32,
    columns: u32,
    count: u32,
    curves: *const f32,
) -> i32 {
    if columns != 4
        || count != WORDS as u32
        || curves.is_null()
        || !super::data_range(curves as usize, WORDS * 4)
    {
        return -22;
    }
    configure(owner, curves, None)
}

pub(crate) unsafe extern "C" fn register(
    owner: u32,
    curves: *const f32,
    model: Option<Model>,
) -> i32 {
    // Legacy callers guarantee exactly 126 values. Never read a fourth
    // column from that buffer. Camera and release calls carry no planes.
    if WORDS != 126 && !curves.is_null() {
        return -95;
    }
    configure(owner, curves, model)
}

unsafe fn configure(owner: u32, curves: *const f32, model: Option<Model>) -> i32 {
    if !cube_runtime::service_owner(owner) {
        return -13;
    }
    if (PROVIDER != 0 && PROVIDER != owner) || DRAWING || IN_LAYOUT {
        return -16;
    }
    if let Some(cb) = model {
        if !curves.is_null() || !cube_runtime::valid_handler(owner, cb as usize) {
            return -13;
        }
    }
    if !curves.is_null() {
        if (curves as usize) & 3 != 0 {
            return -22;
        }
        for i in 0..WORDS {
            let magnitude = curves.cast::<u32>().add(i).read() & 0x7fff_ffff;
            if magnitude > (if i % 2 == 0 { 16f32 } else { 4096f32 }).to_bits() {
                return -22;
            }
        }
    }
    #[cfg(not(chaos_p67_v4))]
    if model.is_none() && !active() {
        // Coalesce rapid edits and refresh only the final geometry. Switching
        // off can also wait for a safe frame without retaining a provider.
        PROVIDER = if curves.is_null() { 0 } else { owner };
        PENDING_CURVES = Some(if curves.is_null() {
            None
        } else {
            Some((curves as *const [u32; WORDS]).read())
        });
        poll();
        return 0;
    }
    release();
    if model.is_none() && curves.is_null() {
        return 0;
    }
    PROVIDER = owner;
    MODEL = model;
    let context = if cfg!(any(chaos_p65, chaos_p67_v4)) {
        1
    } else {
        2
    };
    let request = send(0, 0, context, 0, ptr::null_mut());
    CONTEXT = request == 3;
    #[cfg(not(chaos_p65))]
    {
        ICON_ONLY = matches!(request, 2 | 3);
    }
    if !curves.is_null() {
        CURVES = Some((curves as *const [u32; WORDS]).read());
    }
    poll();
    0
}
unsafe fn release() {
    #[cfg(not(chaos_p67_v4))]
    {
        PENDING_CURVES = None;
    }
    fw::frame_timer_active(false);
    if OWNER != 0 && OWNER == fw::launcher() {
        restore()
    } else {
        forget_owner()
    }
    #[cfg(not(chaos_p65))]
    fw::stop_watch();
    restore_curves();
    CURVES = None;
    #[cfg(not(chaos_p65))]
    {
        ICON_ONLY = false;
    }
    CONTEXT = false;
    FOREGROUND = 0;
    APP_IDS = [0; MAX_ICONS];
    MODEL = None;
    PROVIDER = 0;
    EDIT_GRID = 0;
    FAULT_PENDING = false;
    RENDER_PENDING = false;
    if REFRESH {
        update_curves(fw::launcher());
    }
}
pub(crate) unsafe fn poll() {
    if PROVIDER != 0 && !cube_runtime::live_owner(PROVIDER) {
        MODEL = None;
        release();
        return;
    }
    if super::power() != 2 {
        return;
    }
    if !active() {
        #[cfg(not(chaos_p67_v4))]
        let queued = (&*ptr::addr_of!(PENDING_CURVES)).is_some();
        #[cfg(chaos_p67_v4)]
        let queued = false;
        if queued || (&*ptr::addr_of!(CURVES)).is_some() || REFRESH {
            update_curves(fw::launcher());
        }
    } else {
        if CONTEXT {
            // Observe successful foreground changes, including non-launcher
            // routes. Never send unrelated page IDs to the model.
            let id = platform::p67_transitions::top_id();
            if id != FOREGROUND {
                FOREGROUND = id;
                if !matches!(id, 0 | 16 | 0xffff)
                    && (&*ptr::addr_of!(APP_IDS)).contains(&(id as u16))
                    && send(16, id as usize, 0, 0, ptr::null_mut()) != 0
                {
                    RENDER_PENDING = true;
                }
            }
        }
        tick();
    }
}
static mut OWNER: u32 = 0;
static mut COUNT: usize = 0;
static mut REVISION: u32 = 0;
static mut DRAWING: bool = false;
static mut IN_LAYOUT: bool = false;
static mut RENDER_PENDING: bool = false;
static mut FAULT_PENDING: bool = false;
static mut HOOK_REVISION: u32 = 0;
static mut EDIT_GRID: u32 = 0;

// Geometry only: no LVGL node or Cube pointers are kept here. The UI owner
// serializes draw/layout. A dirty layout must never mix a new model position
// with the previous frame's zoom. Reuse only the last completed presentation
// for this exact grid, count and ordered set of current native children.
#[cfg(not(any(chaos_p65, chaos_p67_v4)))]
static mut PAINTED: [Frame; MAX_ICONS] = [Frame {
    x: 0,
    y: 0,
    diameter: 1,
    visible: 0,
}; MAX_ICONS];
#[cfg(not(any(chaos_p65, chaos_p67_v4)))]
static mut PAINTED_FOR: (u32, usize, u32) = (0, 0, 0);
#[cfg(not(any(chaos_p65, chaos_p67_v4)))]
unsafe fn same_paint(owner: u32, icons: &[u32]) -> bool {
    if !ICON_ONLY || PAINTED_FOR.0 != owner || PAINTED_FOR.1 != icons.len() {
        return false;
    }
    let hash = icons
        .iter()
        .fold(2166136261u32, |h, &p| h.wrapping_mul(16777619) ^ p);
    PAINTED_FOR.2 == hash && HOOK_REVISION == hash
}
unsafe fn forget_owner() {
    OWNER = 0;
    COUNT = 0;
    stop_motion();
    REVISION = 0;
    HOOK_REVISION = 0;
}

/// Always enumerate CURRENT native children; no icon handle is cached between
/// event/timer turns, so uninstall/reorder/rebuild cannot reuse stale handles.
unsafe fn draw() {
    if DRAWING || IN_LAYOUT {
        return;
    }
    let owner = OWNER;
    if owner == 0 || fw::launcher() != owner {
        return;
    }
    let mut icons = [0u32; MAX_ICONS];
    let n = fw::icons(owner, &mut icons);
    if n == 0 {
        FAULT_PENDING = true;
        return;
    }
    if COUNT != n {
        stop_motion();
        COUNT = n;
    }
    DRAWING = true;
    let mut hooks = 2166136261u32;
    for &icon in &icons[..n] {
        hooks = hooks.wrapping_mul(16777619) ^ icon;
    }
    let previous_hooks = HOOK_REVISION;
    if hooks != HOOK_REVISION {
        if HOOK_REVISION != 0 {
            control(12);
        }
        if !fw::hook_icons(&icons[..n]) {
            DRAWING = false;
            FAULT_PENDING = true;
            return;
        }
        HOOK_REVISION = hooks;
    }
    if CONTEXT {
        if HOOK_REVISION != previous_hooks {
            APP_IDS = [0; MAX_ICONS];
            for (i, &icon) in icons[..n].iter().enumerate() {
                let id = fw::app_id(icon) as u16;
                APP_IDS[i] = id;
                send(15, i, id as i32, n as i32, ptr::null_mut());
            }
        }
        let mut key = Frame::default();
        let _layers = send(17, n, fw::entry_top(owner), 0, &mut key);
        #[cfg(not(any(chaos_p65, chaos_p67_v4)))]
        {
            let warm = _layers == 1 && key.visible == 1 && !moving() && fw::entry_top(owner) == 0;
            fw::outgoing_frame(owner, &icons[..n], _layers == 2, warm);
        }
        if !key.valid() || !fw::key_frame(owner, key) {
            DRAWING = false;
            FAULT_PENDING = true;
            return;
        }
    }
    #[cfg(not(any(chaos_p65, chaos_p67_v4)))]
    {
        PAINTED_FOR = (0, 0, 0);
    }
    fw::begin_frame(owner, &icons[..n]);
    for (i, &icon) in icons[..n].iter().enumerate() {
        let f = view_frame(i, n);
        #[cfg(not(any(chaos_p65, chaos_p67_v4)))]
        if ICON_ONLY {
            PAINTED[i] = f;
        }
        if !fw::place(icon, f) {
            DRAWING = false;
            FAULT_PENDING = true;
            return;
        }
    }
    fw::present(owner);
    for (i, &icon) in icons[..n].iter().enumerate() {
        #[cfg(not(any(chaos_p65, chaos_p67_v4)))]
        let f = if ICON_ONLY {
            PAINTED[i]
        } else {
            view_frame(i, n)
        };
        #[cfg(any(chaos_p65, chaos_p67_v4))]
        let f = view_frame(i, n);
        if !fw::geometry_matches(icon, f) {
            DRAWING = false;
            FAULT_PENDING = true;
            return;
        }
    }
    #[cfg(not(any(chaos_p65, chaos_p67_v4)))]
    if ICON_ONLY {
        PAINTED_FOR = (owner, n, hooks);
    }
    // The idle maintenance tick checks the stock revision. No need to hash
    // every native rectangle again during an owned, advancing motion.
    #[cfg(not(any(chaos_p65, chaos_p67_v4)))]
    let hot = ICON_ONLY && moving();
    #[cfg(any(chaos_p65, chaos_p67_v4))]
    let hot = false;
    REVISION = if hot { 0 } else { fw::revision(owner) };
    RENDER_PENDING = false;
    DRAWING = false;
    // PRESENT may start the hub spring without a grid press. Don't wait
    // for the slower maintenance queue to arm the existing frame timer.
    #[cfg(not(any(chaos_p65, chaos_p67_v4)))]
    if CONTEXT && moving() && fw::visible(owner) {
        fw::frame_timer_active(true);
    }
}

/// Layout callbacks must settle: no visibility/zoom/style changes, hooks,
/// allocation, animation deletion, invalidation, I/O or detach here. Clearing
/// HIDDEN on an already visible icon dirties its parent again in this firmware.
#[cfg(not(chaos_p65))]
unsafe extern "C" fn layout_event(object: u32, _data: u32) {
    if object != OWNER || !active() || DRAWING || IN_LAYOUT || FAULT_PENDING {
        return;
    }
    IN_LAYOUT = true;
    let mut icons = [0u32; MAX_ICONS];
    let n = fw::icons(object, &mut icons);
    if n == 0 {
        FAULT_PENDING = true;
    } else {
        if n != COUNT {
            RENDER_PENDING = true;
        }
        #[cfg(not(chaos_p67_v4))]
        let reuse = same_paint(object, &icons[..n]);
        for (i, &icon) in icons[..n].iter().enumerate() {
            #[cfg(not(chaos_p67_v4))]
            let f = if reuse { PAINTED[i] } else { view_frame(i, n) };
            #[cfg(chaos_p67_v4)]
            let f = view_frame(i, n);
            if !fw::layout_rect(icon, f) {
                FAULT_PENDING = true;
                break;
            }
        }
        if !FAULT_PENDING {
            fw::commit_rects(object);
        }
    }
    IN_LAYOUT = false;
}

unsafe fn consume_fault() {
    if FAULT_PENDING {
        release();
    }
}
unsafe fn restore() {
    control(12);
    if OWNER == 0 {
        return;
    }
    let mut icons = [0u32; MAX_ICONS];
    let n = fw::icons(OWNER, &mut icons);
    let owner = OWNER;
    OWNER = 0;
    COUNT = 0;
    stop_motion();
    REVISION = 0;
    HOOK_REVISION = 0;
    fw::detach(owner, &icons[..n]);
}

/// Can run from an entry notification before the maintenance queue. No file
/// I/O here: native construction may make the grid ready during the gesture.
unsafe fn prepare(grid: u32) -> bool {
    if grid == 0 || DRAWING || IN_LAYOUT || FAULT_PENDING || !fw::supported(grid) {
        return false;
    }
    if OWNER != 0 && OWNER != grid {
        // The native destructor normally clears this first. Never dereference
        // an old global/owner if the parent membership no longer matches.
        forget_owner();
    }
    if OWNER == grid {
        return true;
    }
    let mut icons = [0u32; MAX_ICONS];
    let n = fw::icons(grid, &mut icons);
    if n == 0 {
        return false;
    }
    OWNER = grid;
    COUNT = n;
    stop_motion();
    let returning = EDIT_GRID == grid && fw::visible(grid);
    if returning {
        for (i, &icon) in icons[..n].iter().enumerate() {
            let mut f = fw::current_frame(icon).unwrap_or_else(|| view_frame(i, n));
            send(10, i, 0, 0, &mut f);
        }
        fw::stop_return_animations(grid, &icons[..n]);
    }
    if !fw::attach(grid, &icons[..n]) {
        OWNER = 0;
        COUNT = 0;
        stop_motion();
        return false;
    }
    if returning {
        cancel_input(); // A press caught during reflow cannot launch later.
        send(11, now() as usize, n as i32, 0, ptr::null_mut());
    }
    EDIT_GRID = 0;
    RENDER_PENDING = true;
    fw::frame_timer_active(fw::visible(grid) && moving());

    true
}

unsafe fn tick() {
    consume_fault();
    if !active() {
        return;
    }
    let grid = fw::launcher();
    if EDIT_GRID != 0 && (!active() || EDIT_GRID != grid) {
        EDIT_GRID = 0;
    }
    if OWNER != 0 && OWNER != grid {
        forget_owner();
    }
    let fast = fw::frame_timer_start();
    if grid == 0 {
        #[cfg(not(chaos_p65))]
        fw::stop_watch();
        fw::frame_timer_active(false);
        return;
    }
    if !fw::supported(grid) {
        restore();
        #[cfg(not(chaos_p65))]
        fw::watch_entry(grid);
        fw::frame_timer_active(false);
        return;
    }
    #[cfg(not(chaos_p65))]
    fw::watch_entry(grid);
    if !prepare(grid) {
        #[cfg(not(chaos_p65))]
        fw::watch_entry(grid);
        return;
    }
    let mut changed = false;
    // Attach and prepare while off-screen, before the native entry animation
    // exposes its first frame. The motion observer synchronizes native resets.
    if !fw::visible(grid) {
        cancel_input();
        finish_return();
    } else if !fast {
        changed |= advance();
    }
    // Also repairs native entry transitions or an app-list refresh. All writes
    // target this verified launcher's own native images, never other apps.
    changed |= RENDER_PENDING;
    RENDER_PENDING = false;
    if changed || (!moving() && fw::revision(grid) != REVISION) {
        draw();
    }
    fw::frame_timer_active(fw::visible(grid) && moving());
    consume_fault();
}

/// A separate UI animation timer; the general 150 ms maintenance queue keeps
/// its original cadence. An idle/off-screen cloud releases its timer.
unsafe extern "C" fn animation_tick(_timer: u32) {
    if !active() || OWNER == 0 || fw::launcher() != OWNER || !fw::visible(OWNER) {
        finish_return();
        fw::frame_timer_active(false);
        return;
    }
    if !fw::supported(OWNER) {
        fw::frame_timer_active(false);
        return;
    }
    let mut changed = advance();
    changed |= RENDER_PENDING;
    RENDER_PENDING = false;
    if changed {
        draw();
    }
    consume_fault();
    fw::frame_timer_active(moving() || RENDER_PENDING);
}

#[cfg(not(chaos_p65))]
unsafe extern "C" fn entry_event(event: u32) {
    if !active()
        || DRAWING
        || IN_LAYOUT
        || !matches!(platform::lv_event_get_code(event as _), 9 | 11 | 12)
    {
        return;
    }
    let grid = fw::launcher();
    if grid != 0 && fw::entry_source(grid, event) && prepare(grid) {
        cancel_input();
        finish_return();
        // This observer runs after the native position callback and before
        // drawing. No timer-sized interval showing the stock geometry.
        if RENDER_PENDING || fw::revision(OWNER) != REVISION {
            draw();
        }
    }
}

/// Called before the native/C-background position callback can capture a
/// stock screenshot. The post observer alone runs too late for that image.
#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
unsafe fn before_scroll(event: u32) -> u32 {
    let code = platform::lv_event_get_code(event as _);
    if DRAWING || IN_LAYOUT || !matches!(code, 9 | 11 | 12) {
        return 0;
    }
    let grid = fw::launcher();
    let live = code == 9 && grid != 0 && live::begin(grid, event);
    if !active() {
        return (live && fw::begin_transition(grid, event, true)) as u32;
    }
    if grid == 0 || !fw::entry_source(grid, event) || !prepare(grid) {
        return 0;
    }
    cancel_input();
    finish_return();
    if code != 9 {
        if RENDER_PENDING || fw::revision(grid) != REVISION {
            draw();
        }
        return 0; // Native end/position bookkeeping must still run.
    }
    if !fw::clear_snapshot(OWNER) {
        RENDER_PENDING = true; // A transient/foreign snapshot is retried later.
        return 0;
    }
    draw();
    if FAULT_PENDING {
        return 0;
    }
    fw::begin_transition(OWNER, event, live) as u32
}

pub(crate) unsafe fn destroyed(object: u32) {
    if EDIT_GRID == object {
        EDIT_GRID = 0;
    }
    if OWNER == object {
        OWNER = 0;
        COUNT = 0;
        stop_motion();
        HOOK_REVISION = 0;
    }
}

unsafe extern "C" fn class_event(_class: u32, event: u32) {
    if OWNER == 0 || fw::current_target(event) != OWNER {
        fw::native_event(event);
        return;
    }
    let code = platform::lv_event_get_code(event as _);
    if control(13) {
        fw::base_event(event);
        return;
    }
    if code == 5 && control(5) && fw::pressed_icon(event, OWNER) {
        // Atomically release our layout/callbacks before entering the native
        // editor. No intermediate stock refresh and no second 150 ms handoff.
        let owner = OWNER;
        let mut icons = [0u32; MAX_ICONS];
        let n = fw::icons(owner, &mut icons);
        if n == 0 {
            FAULT_PENDING = true;
            return;
        }
        OWNER = 0;
        EDIT_GRID = owner;
        COUNT = 0;
        REVISION = 0;
        HOOK_REVISION = 0;
        stop_motion();
        RENDER_PENDING = false;
        fw::frame_timer_active(false);
        fw::detach_for_edit(owner, &icons[..n]);
        fw::native_event(event);
        return;
    }
    if code == 1 {
        fw::native_event(event);
    } else {
        fw::base_event(event);
    }
    if OWNER == 0 {
        return;
    }
    match code {
        1 => {
            #[cfg(chaos_application_service)]
            {
                LAST_GRID_FRAME = None;
            }
            let p = fw::point(event);
            send(1, 0, p.x, p.y, ptr::null_mut());
            fw::navigation(OWNER, event, 0);
            fw::frame_timer_active(true);
        }
        2 => {
            // PRESSING, one real 32-bit x/y vector
            let p = fw::vector(event);
            if send(2, COUNT, p.x, p.y, ptr::null_mut()) != 0 {
                RENDER_PENDING = true;
            }
            let chain = match send(8, 0, 0, 0, ptr::null_mut()) {
                1 => 0x100,
                2 => 0x200,
                _ => 0,
            };
            fw::navigation(OWNER, event, chain);
            fw::frame_timer_active(true);
        }
        3 | 20 => {
            cancel_input();
            fw::frame_timer_active(RENDER_PENDING);
        } // PRESS_LOST / INDEV_RESET
        8 => {
            control(3);
            fw::frame_timer_active(moving() || RENDER_PENDING);
        }
        _ => {}
    }
}

unsafe extern "C" fn click_event(event: u32) -> u32 {
    if control(13) {
        return 0;
    }
    let icon = fw::current_target(event);
    if OWNER != 0 && fw::parent(icon) == OWNER && control(5) {
        // The native callback receives its unmodified target and app_id.
        // No synthetic page keys, registry writes or copied icon resources.
        fw::launch(event);
    }
    0
}
