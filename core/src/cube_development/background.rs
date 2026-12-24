//! UI-owner scene compositor. Only the native dial API supplies pixels.
//! The independent filters come from the owning Cube. Never sample an overlay.
use crate::{
    components, cube_runtime,
    platform::{
        self,
        watch_display::{self as display, home},
    },
};
use core::{ffi::c_void, ptr};
mod controls;
mod selector;
mod surfaces;
type Obj = *mut c_void;
pub(crate) type Filter = unsafe extern "C" fn(*mut u8, u32, u32) -> i32;
pub(crate) type Configure =
    extern "C" fn(u32, u32, u32, Option<Filter>, Option<Filter>, u32) -> i32;
pub(crate) type SplitConfigure =
    extern "C" fn(u32, u32, u32, Option<Filter>, Option<Filter>, u32, u32) -> i32;
#[path = "scene_pixels.rs"]
mod pixels;
use display::texture::{Batch, Buffer, Texture};
use pixels::{AREA, ATLAS, H, SAMPLE_H, SAMPLE_W, SCREEN, W};
const SPLIT_MATERIAL: u32 = 1 << 8;
const KEEP_SNAPSHOT: u32 = 1 << 9;
const DELETE: u32 = 36;
#[derive(Clone, Copy)]
struct Config {
    owner: u32,
    flags: u32,
    period: u32,
    glass_period: u32,
    back: Option<Filter>,
    glass: Option<Filter>,
    alpha: u32,
}
impl Config {
    fn clear_dial(self) -> bool {
        cfg!(chaos_p65) && self.flags & 64 != 0 && self.flags & 15 != 0
    }
    fn uses_frame(self) -> bool {
        self.back.is_some() || self.clear_dial()
    }
    fn frozen(self) -> bool {
        !self.clear_dial()
            && (self.back.is_some() || self.glass.is_some() || self.flags & KEEP_SNAPSHOT != 0)
            && (self.back.is_none() || self.period == 0)
            && (self.glass.is_none() || self.glass_period == 0)
    }
}
#[repr(align(64))]
struct Pixels([u32; AREA]);
static mut FRAMES: [Texture; 2] = [const { Texture::EMPTY }; 2];
static mut RAW: Pixels = Pixels([0; AREA]);
static mut WORK: Pixels = Pixels([0; AREA]);
static mut FROZEN: Option<(u32, u32)> = None;
static mut MATERIAL: [Buffer; 2] = [const { Buffer::EMPTY }; 2];
static mut FRONT: usize = 0;
static mut LAST_ROOTS: [u32; 5] = [0; 5];
static mut ASLEEP: bool = false;
static mut RETIRED: bool = false;
static mut ACTIVE: usize = 0;
#[cfg(not(chaos_p67_v4))]
static mut FRAME_ID: u32 = 0;
static mut GENERATION: u32 = 0;
static mut SETTINGS: Option<Config> = None;
static mut CACHE: Cache = Cache::new();
static mut GLASS_CACHE: Cache = Cache::new();
static mut REFRESH_PREVIEWS: bool = false;
#[path = "scene_cache.rs"]
mod cache;
use cache::Cache;
#[derive(Clone, Copy, Default)]
struct Layer {
    parent: u32,
    view: u32,
    opacity: u32,
    texture: u32,
}
static mut LAYERS: [Layer; 5] = [Layer {
    parent: 0,
    view: 0,
    opacity: 0,
    texture: 0,
}; 5];
unsafe extern "C" fn gone(e: Obj) {
    if e.is_null() || e.cast::<u32>().read() != e.cast::<u32>().add(1).read() {
        return;
    }
    let obj = platform::motion_event_object(e) as u32;
    for (i, layer) in (&mut *ptr::addr_of_mut!(LAYERS)).iter_mut().enumerate() {
        if layer.view == obj {
            layer.view = 0;
            layer.texture = 0;
        }
        if layer.parent == obj {
            display::grid::live::detach(i, obj, true);
            *layer = Layer::default();
        }
    }
}
unsafe fn dispose(i: usize) {
    let last = core::mem::take(&mut LAYERS[i]);
    if last.parent == 0 {
        return;
    }
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    if i == 1 {
        home::battery::clear();
        RETIRED = true;
    }
    display::grid::live::detach(i, last.parent, false);
    if last.view != 0 && home::contains(last.parent, last.view) {
        platform::lvx_object_delete(last.view as Obj);
    }
    if last.opacity != 0 && home::style(last.parent, 0x1d) == 0 {
        home::set(last.parent, 0x1d, last.opacity);
    }
    home::unlisten(last.parent, gone);
}
unsafe fn apply_layer(i: usize, p: u32, transparent: bool, texture: u32) -> bool {
    let mut dirty = false;
    if LAYERS[i].parent != p {
        dispose(i);
        if p == 0 {
            return false;
        }
        if !home::listen(p, gone, DELETE) {
            return false;
        }
        LAYERS[i].parent = p;
        dirty = true;
    }
    if p == 0 {
        return false;
    }
    if transparent {
        let old = home::style(p, 0x1d);
        if old != 0 {
            LAYERS[i].opacity = old;
            home::set(p, 0x1d, 0);
            dirty = true;
        }
    } else if texture != 0 {
        if let Some(cfg) = SETTINGS.filter(|c| c.period != 0 || cfg!(chaos_p65)) {
            if display::grid::live::bind(i, p, cfg.owner, texture, cfg.period != 0) {
                let old = core::mem::take(&mut LAYERS[i].view);
                if old != 0 && home::contains(p, old) {
                    platform::lvx_object_delete(old as Obj);
                }
                let changed = LAYERS[i].texture != texture;
                LAYERS[i].texture = texture;
                return dirty || changed;
            }
            display::grid::live::detach(i, p, false);
            // Watch activity code indexes its children directly. A missing
            // draw listener must never shift those native child indices.
            if cfg!(chaos_p65) {
                LAYERS[i].texture = 0;
                return dirty;
            }
        }
        let v = LAYERS[i].view;
        if v == 0 {
            let obj = (components::image_backend().create)(p as Obj, texture as _);
            if obj.is_null() {
                return false;
            }
            if !home::listen(obj as u32, gone, DELETE) {
                platform::lvx_object_delete(obj);
                return false;
            }
            LAYERS[i].view = obj as u32;
            display::fit_backdrop(obj);
            LAYERS[i].texture = texture;
            dirty = true;
        } else if LAYERS[i].texture != texture {
            platform::lv_image_set_src(v as Obj, texture as _);
            LAYERS[i].texture = texture;
            dirty = true;
        }
    }
    dirty
}
unsafe fn reset() {
    SETTINGS = None;
    FROZEN = None;
    LAST_ROOTS = [0; 5];
    ASLEEP = false;
    RETIRED = true;
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    home::battery::clear();
    #[cfg(chaos_p65)]
    home::watch_art::clear();
    controls::clear();
    surfaces::reset();
    for i in 0..5 {
        let p = LAYERS[i].parent;
        dispose(i);
        if p != 0 && home::stable() {
            home::refresh(i, p);
        }
    }
    CACHE = Cache::new();
    GLASS_CACHE = Cache::new();
    REFRESH_PREVIEWS = false;
    reclaim();
}
unsafe fn reclaim() {
    #[cfg(chaos_p65)]
    { RETIRED |= home::watch_art::pending(); }
    if !RETIRED {
        return;
    }
    let mut batch = Batch::default();
    let mut done = controls::retire(&mut batch);
    #[cfg(chaos_p65)]
    { done &= home::watch_art::retire(&mut batch); }
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    { done &= home::battery::retire(&mut batch); }
    if !SETTINGS.is_some_and(Config::uses_frame) {
        for image in &mut *ptr::addr_of_mut!(FRAMES) {
            done &= image.retire(&mut batch);
        }
    }
    if !SETTINGS.is_some_and(|c| c.glass.is_some()) {
        for atlas in &mut *ptr::addr_of_mut!(MATERIAL) {
            atlas.clear();
        }
    }
    RETIRED = !done;
}
pub(crate) extern "C" fn register(owner: u32, filter: Option<Filter>, interval: u32) -> i32 {
    configure(owner, filter.is_some() as u32, interval, filter, None, 0)
}
pub(crate) extern "C" fn configure(
    owner: u32,
    flags: u32,
    period: u32,
    back: Option<Filter>,
    glass: Option<Filter>,
    alpha: u32,
) -> i32 {
    configure_split(owner, flags, period, back, glass, alpha, period)
}
pub(crate) extern "C" fn configure_split(
    owner: u32,
    flags: u32,
    period: u32,
    back: Option<Filter>,
    glass: Option<Filter>,
    alpha: u32,
    glass_period: u32,
) -> i32 {
    unsafe {
        if !cube_runtime::service_owner(owner) {
            return -13;
        }
        if SETTINGS.is_some_and(|cfg| cfg.owner != owner) {
            return -16;
        }
        if flags > 1023
            || (flags & KEEP_SNAPSHOT != 0
                && (flags & !128 != KEEP_SNAPSHOT || period != 0 || glass_period != 0))
            || (flags & SPLIT_MATERIAL != 0 && glass.is_none())
            || alpha > 100
            || (glass_period != 0 && !(100..=5000).contains(&glass_period))
            || (period != 0 && !(100..=5000).contains(&period))
            || (flags & 15 != 0 && flags & 64 == 0) != back.is_some()
            || (flags & 48 != 0) != glass.is_some()
            || flags & 0xa0 == 0xa0
        {
            return -22;
        }
        for callback in [back, glass].into_iter().flatten() {
            if !cube_runtime::valid_handler(owner, callback as usize) {
                return -13;
            }
        }
        let next = Config {
            owner,
            flags,
            // The clear mode has no filter callback. Separate watch activities
            // still need the native dial, with the same idle backoff as V3.
            period: if cfg!(chaos_p65) && flags & 64 != 0 && period == 0 {
                500
            } else {
                period
            },
            glass_period,
            back,
            glass,
            alpha,
        };
        // Pixel edits and region changes in static mode reprocess the same
        // unmodified frame. Re-entering the mode obtains a fresh snapshot.
        let frozen = if next.frozen() && SETTINGS.is_some_and(Config::frozen) {
            FROZEN
        } else {
            None
        };
        reset();
        if flags != 0 {
            SETTINGS = Some(next);
            FROZEN = frozen;
        }
        0
    }
}

unsafe fn visible(p: u32) -> bool {
    if p == 0 || home::flags(p) & 1 != 0 {
        return false;
    }
    let (x, y, w, h) = home::rect(p);
    w > 0 && h > 0 && x < W as i32 && y < H as i32 && x.saturating_add(w) > 0 && y.saturating_add(h) > 0
}

// Compare the small sample first. A changed dial needs one full-resolution
// copy while we still hold its native snapshot. The glass filter can reuse
// the sample, and the front buffer never references the borrowed pixels.
#[cfg(chaos_p65)]
unsafe fn capture_clear(
    raw: &mut [u32; AREA],
    id: u32,
    bg: &mut Cache,
    batch: &mut Batch,
    now: u32,
) -> Option<u32> {
    let next = ACTIVE ^ 1;
    let mut hash = 0;
    let captured = display::clear_dial(raw, |sample, bytes, stride| {
        hash = cache::signature(sample);
        if !bg.changed(id, hash) {
            return true;
        }
        let mut copied = false;
        FRAMES[next].paint(batch, W, H, false, |out| {
            copied = display::copy_dial(bytes, stride, out);
        }).is_some() && copied
    });
    if !captured || id != home::dial_id() || bg.expired(platform::motion_milliseconds().unwrap_or(now)) {
        return None;
    }
    if bg.changed(id, hash) {
        ACTIVE = next;
        FRAME_ID = FRAME_ID.wrapping_add(1);
    }
    bg.publish(id, hash);
    Some(hash)
}

unsafe fn update(cfg: Config, now: u32, roots: [u32; 5], batch: &mut Batch, sliding: bool) {
    let id = home::dial_id();
    let bg = &mut *ptr::addr_of_mut!(CACHE);
    let buttons = &mut *ptr::addr_of_mut!(GLASS_CACHE);
    // All visible consumers share a single adaptive probe, even when a
    // live panel is fully open and the dial underneath is still animating.
    let back_due = if !cfg.uses_frame() {
        false
    } else if sliding
        || (cfg.period != 0
            && bg.ready
            && roots
                .iter()
                .enumerate()
                .any(|(i, &p)| cfg.flags & (1 << i.min(3)) != 0 && visible(p)))
    {
        bg.live_due(now, id, cfg.period)
    } else {
        roots
            .iter()
            .enumerate()
            .any(|(i, &root)| root != 0 && cfg.flags & (1 << i.min(3)) != 0)
            && bg.due(now, id, cfg.period, false)
    };
    let shown = !sliding
        && ((cfg.flags & 16 != 0 && visible(roots[1]))
            || (cfg.flags & 32 != 0 && visible(roots[0]) && visible(home::style_button(roots[0]))));
    let glass = cfg
        .glass
        .filter(|_| shown && buttons.due(now, id, cfg.glass_period, true));
    if !back_due && glass.is_none() {
        return;
    }
    let raw = &mut *ptr::addr_of_mut!(RAW.0);
    let clock = || platform::motion_milliseconds().unwrap_or(now);
    let source = FROZEN;
    #[cfg(chaos_p65)]
    let source = if back_due && cfg.clear_dial() {
        let Some(hash) = capture_clear(raw, id, bg, batch, now) else {
            return;
        };
        Some((id, hash))
    } else {
        source
    };
    let (id, hash) = if let Some(source) = source {
        source
    } else {
        if !display::thumbnail(raw) || id != home::dial_id() {
            return;
        }
        let source = (id, cache::signature(raw));
        if cfg.frozen() {
            FROZEN = Some(source);
        }
        source
    };
    let working = &mut *ptr::addr_of_mut!(WORK.0);
    if let Some(filter) = cfg.back.filter(|_| back_due) {
        if !bg.changed(id, hash) {
            bg.publish(id, hash);
        } else if !bg.expired(clock()) {
            working.copy_from_slice(raw);
            if filter(working.as_mut_ptr().cast(), SAMPLE_W as u32, SAMPLE_H as u32) == 0 && !bg.expired(clock()) {
                let next = ACTIVE ^ 1;
                if FRAMES[next]
                    .paint(batch, W, H, false, |out| {
                        pixels::expand::<1>(working, out)
                    })
                    .is_some()
                    && !bg.expired(clock())
                {
                    ACTIVE = next;
                    #[cfg(not(chaos_p67_v4))]
                    { FRAME_ID = FRAME_ID.wrapping_add(1); }
                    bg.publish(id, hash);
                }
            }
        }
    }
    if let Some(filter) = glass {
        if !buttons.changed(id, hash) {
            buttons.publish(id, hash);
        } else if !buttons.expired(clock()) {
            working.copy_from_slice(raw);
            if filter(working.as_mut_ptr().cast(), SAMPLE_W as u32, SAMPLE_H as u32) != 0 {
                return;
            }
            let next = FRONT ^ 1;
            let Some(atlas) = MATERIAL[next].prepare(ATLAS) else {
                return;
            };
            pixels::expand::<2>(working, atlas);
            if cfg.flags & SPLIT_MATERIAL != 0 && filter(atlas.as_mut_ptr().cast(), (W / 2) as u32, (H / 2) as u32) != 0 {
                return;
            }
            if !buttons.expired(clock()) {
                FRONT = next;
                GENERATION = GENERATION.wrapping_add(1).max(1);
                buttons.publish(id, hash);
            }
        }
    }
}

unsafe fn backdrop() -> Option<&'static [u32; SCREEN]> {
    if !CACHE.ready {
        return None;
    }
    FRAMES[ACTIVE].read()
}
unsafe fn material() -> Option<&'static [u32; ATLAS]> {
    if !GLASS_CACHE.ready {
        return None;
    }
    MATERIAL[FRONT].read()
}

// Follow the same immutable frame that the live control panel will draw.
// The scroll observer runs before rendering and never captures the dial.
#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
pub(crate) unsafe fn follow_battery(root: u32) {
    let layer = LAYERS[1];
    let Some(cfg) = SETTINGS else { return };
    if root == 0 || layer.parent != root || layer.texture != FRAMES[ACTIVE].handle()
        || cfg.flags & 2 == 0 || !cfg.uses_frame()
    {
        return;
    }
    if let (Some(frame), Some(now)) = (backdrop(), platform::motion_milliseconds()) {
        let live = cfg.period != 0 && layer.view == 0;
        REFRESH_PREVIEWS |= home::battery::update(
            root, frame, FRAME_ID, now, true, live, &mut Batch::default(),
        );
    }
}

pub(crate) unsafe fn tick() {
    reclaim();
    let Some(cfg) = SETTINGS else {
        return;
    };
    if !cube_runtime::live_owner(cfg.owner) {
        reset();
        return;
    }
    if display::power() != 2 {
        ASLEEP = true;
        controls::animate(false);
        return;
    }
    let Some(now) = platform::motion_milliseconds() else {
        return;
    };
    let roots = home::roots();
    if ASLEEP || LAST_ROOTS != roots {
        (&mut *ptr::addr_of_mut!(CACHE)).wake();
        (&mut *ptr::addr_of_mut!(GLASS_CACHE)).wake();
        ASLEEP = false;
        LAST_ROOTS = roots;
    }
    // An app temporarily hides the entire home scene. Do not tear down
    // its still-mounted layers while it is covered. DELETE callbacks retire
    // destroyed nodes, and a different root is rebound on return.
    if roots == [0; 5] {
        controls::animate(false);
        return;
    }
    let mut batch = Batch::default();
    if cfg.flags & 128 != 0 && selector::poll(roots[0], now, &mut batch) {
        // A native layout write can destroy the panel synchronously.
        return;
    }
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    if cfg.flags & 2 != 0 && cfg.uses_frame() {
        home::battery::prepare(now);
    }
    controls::animate(
        (cfg.flags & (128 | 32) != 0 && visible(roots[0]))
            || (cfg.flags & 16 != 0 && visible(roots[1]))
            || (cfg!(not(any(chaos_p67_v4, chaos_p65)))
                && cfg.flags & 2 != 0 && cfg.uses_frame() && visible(roots[1])),
    );
    let mut sliding = false;
    if cfg.period != 0 && cfg.uses_frame() {
        for (i, &root) in roots.iter().enumerate() {
            if root != 0 && cfg.flags & (1 << i.min(3)) != 0 {
                // Lazy tiles can first appear mid-swipe. Attach only the
                // draw listener to the last complete frame, never a new image.
                if CACHE.ready
                    && LAYERS[i].parent == 0
                    && home::listen(root, gone, DELETE)
                {
                    let texture = FRAMES[ACTIVE].handle();
                    if display::grid::live::bind(i, root, cfg.owner, texture, true) {
                        LAYERS[i] = Layer {
                            parent: root,
                            texture,
                            ..Layer::default()
                        };
                    } else {
                        home::unlisten(root, gone);
                    }
                }
                sliding |= display::grid::live::sampling(i, root);
            }
        }
    }
    if sliding {
        // No view creation, layout changes or other panel snapshots during
        // the gesture. The UI owner publishes only a fully painted frame.
        if !platform::p67_transitions::frame_idle() {
            #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
            follow_battery(roots[1]);
            return;
        }
        let previous = ACTIVE;
        update(cfg, now, roots, &mut batch, true);
        #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
        if LAYERS[1].parent == roots[1] && LAYERS[1].view == 0 {
            if let Some(frame) = backdrop() {
                REFRESH_PREVIEWS |= home::battery::update(roots[1], frame, FRAME_ID, now, true, true, &mut batch);
            }
        }
        if ACTIVE != previous {
            let texture = FRAMES[ACTIVE].handle();
            for (i, &root) in roots.iter().enumerate() {
                if root != 0 && LAYERS[i].parent == root && LAYERS[i].view == 0 {
                    display::grid::live::present(i, root, texture);
                    LAYERS[i].texture = texture;
                }
            }
            // The ring can wrap back to the same descriptor before settle.
            // Refresh a native preview once, even when its pointer is unchanged.
            REFRESH_PREVIEWS = true;
        }
        return;
    }
    if !home::stable() || home::moving(&roots) {
        #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
        follow_battery(roots[1]);
        (&mut *ptr::addr_of_mut!(CACHE)).motion(now);
        (&mut *ptr::addr_of_mut!(GLASS_CACHE)).motion(now);
        return;
    }
    if !(&*ptr::addr_of!(CACHE)).settled(now) {
        return;
    }
    update(cfg, now, roots, &mut batch, false);
    let texture = if CACHE.ready && cfg.uses_frame() {
        FRAMES[ACTIVE].handle()
    } else {
        0
    };
    let transparent = cfg.flags & 64 != 0;
    let clear_native = transparent && texture == 0;
    let mut dirty = if REFRESH_PREVIEWS { cfg.flags & 14 } else { 0 };
    REFRESH_PREVIEWS = false;
    for (i, &p) in roots.iter().enumerate() {
        let enabled = cfg.flags & (1 << i.min(3)) != 0 && (texture != 0 || transparent);
        if apply_layer(i, if enabled { p } else { 0 }, clear_native, texture) {
            dirty |= 1 << i;
        }
    }
    let parents = core::array::from_fn(|i| {
        if clear_native || LAYERS[i].texture != 0 {
            LAYERS[i].parent
        } else {
            0
        }
    });
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    if parents[1] != 0 && !transparent {
        if let Some(frame) = backdrop() {
            let live = cfg.period != 0 && LAYERS[1].view == 0;
            if home::battery::update(parents[1], frame, FRAME_ID, now, false, live, &mut batch) {
                dirty |= 2;
            }
        }
    }
    #[cfg(chaos_p65)]
    if home::watch_art::update(roots[1], parents[1] != 0,
        ((cfg.flags & 16 != 0 && material().is_some()) || (transparent && parents[1] != 0))
            .then_some(cfg.alpha),
        backdrop(), FRAME_ID, &mut batch) {
        dirty |= 2;
    }
    dirty |= surfaces::update(now, parents, transparent);
    if let Some(atlas) = material() {
        dirty |= controls::update(roots, cfg.flags, cfg.alpha, GENERATION, atlas, &mut batch);
    }
    for i in 1..4 {
        if dirty & (1 << i) != 0 {
            home::refresh(i, roots[i]);
        }
    }
}
