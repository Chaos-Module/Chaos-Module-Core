//! UI-owner scene compositor. Only the native dial API supplies pixels.
//! The independent filters come from the owning Cube. Never sample an overlay.
use crate::{
    components, cube_runtime,
    platform::{
        self,
        p67_display::{self as display, home},
    },
};
use core::{ffi::c_void, ptr};
mod controls;
mod surfaces;
type Obj = *mut c_void;
pub(crate) type Filter = unsafe extern "C" fn(*mut u8, u32, u32) -> i32;
pub(crate) type Configure =
    extern "C" fn(u32, u32, u32, Option<Filter>, Option<Filter>, u32) -> i32;
pub(crate) type SplitConfigure =
    extern "C" fn(u32, u32, u32, Option<Filter>, Option<Filter>, u32, u32) -> i32;
const AREA: usize = 84 * 120;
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
#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct Descriptor([u32; 7]);
impl Descriptor {
    unsafe fn publish(&mut self, w: usize, h: usize, pixels: *const u32) {
        if self.0[0] != 0 {
            home::drop_image(self as *const Self as u32);
        }
        self.0 = [
            0x1019,
            ((h as u32) << 16) | w as u32,
            4 * w as u32,
            (w * h * 4) as u32,
            pixels as u32,
            0,
            0,
        ];
        home::clean(self);
    }
}
#[repr(align(64))]
struct Pixels([u32; AREA]);
static mut SOURCE: [Descriptor; 2] = [Descriptor([0; 7]); 2];
static mut FRAMES: [Pixels; 2] = [const { Pixels([0; AREA]) }; 2];
static mut RAW: Pixels = Pixels([0; AREA]);
static mut GLASS: Pixels = Pixels([0; AREA]);
static mut ACTIVE: usize = 0;
static mut GENERATION: u32 = 0;
static mut SETTINGS: Option<Config> = None;
static mut CACHE: Cache = Cache::new();
static mut GLASS_CACHE: Cache = Cache::new();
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
    let obj = platform::motion_event_object(e) as u32;
    for layer in &mut *ptr::addr_of_mut!(LAYERS) {
        if layer.view == obj {
            layer.view = 0;
            layer.texture = 0;
        }
        if layer.parent == obj {
            *layer = Layer::default();
        }
    }
}
unsafe fn dispose(i: usize) {
    let last = core::mem::take(&mut LAYERS[i]);
    if last.parent == 0 {
        return;
    }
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
        if flags > 255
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
        reset();
        if flags != 0 {
            SETTINGS = Some(Config {
                owner,
                flags,
                period,
                glass_period,
                back,
                glass,
                alpha,
            });
        }
        0
    }
}
unsafe fn update(cfg: Config, now: u32) {
    if cfg.back.is_none() && cfg.glass.is_none() {
        return;
    }
    let id = home::dial_id();
    let back = cfg
        .back
        .filter(|_| (&mut *ptr::addr_of_mut!(CACHE)).due(now, id, cfg.period, false));
    let glass = cfg
        .glass
        .filter(|_| (&mut *ptr::addr_of_mut!(GLASS_CACHE)).due(now, id, cfg.glass_period, true));
    if back.is_none() && glass.is_none() {
        return;
    }
    // Borrow at most one snapshot for both clocks. Only publish a layer
    // once its filter succeeds. A failed callback cannot corrupt live pixels.
    let raw = &mut *ptr::addr_of_mut!(RAW);
    if !display::thumbnail(&mut raw.0) {
        return;
    }
    let hash = cache::signature(&raw.0);
    if back.is_some() && !(&*ptr::addr_of!(CACHE)).changed(id,hash) {
        (&mut *ptr::addr_of_mut!(CACHE)).publish(id,hash);
    } else if let Some(f) = back {
        let next = ACTIVE ^ 1;
        let frame = &mut *ptr::addr_of_mut!(FRAMES[next]);
        frame.0.copy_from_slice(&raw.0);
        if f(frame.0.as_mut_ptr().cast(), 84, 120) == 0 {
            home::clean(frame);
            SOURCE[next].publish(84, 120, frame.0.as_ptr());
            ACTIVE = next;
            (&mut *ptr::addr_of_mut!(CACHE)).publish(id, hash);
        }
    }
    if glass.is_some() && !(&*ptr::addr_of!(GLASS_CACHE)).changed(id,hash) {
        (&mut *ptr::addr_of_mut!(GLASS_CACHE)).publish(id,hash);
    } else if let Some(f) = glass {
        if f(raw.0.as_mut_ptr().cast(), 84, 120) == 0 {
            (&mut *ptr::addr_of_mut!(GLASS)).0.copy_from_slice(&raw.0);
            GENERATION = GENERATION.wrapping_add(1);
            (&mut *ptr::addr_of_mut!(GLASS_CACHE)).publish(id, hash);
        }
    }
}
/// Glass snapshot for the s541 selector bar: the last independently filtered
/// dial thumbnail plus its generation counter, when a glass filter is active.
pub(super) unsafe fn glass_state() -> Option<(*const Pixels, u32)> {
    if SETTINGS.is_some_and(|c| c.glass.is_some())
        && GLASS_CACHE.ready
        && GENERATION != 0
    {
        Some((ptr::addr_of!(GLASS), GENERATION))
    } else {
        None
    }
}
pub(crate) unsafe fn tick() {
    let Some(cfg) = SETTINGS else {
        return;
    };
    if !cube_runtime::live_owner(cfg.owner) {
        reset();
        return;
    }
    if display::power() != 2 {
        (&mut *ptr::addr_of_mut!(CACHE)).wake();
        (&mut *ptr::addr_of_mut!(GLASS_CACHE)).wake();
        return;
    }
    let Some(now) = platform::motion_milliseconds() else {
        return;
    };
    let roots = home::roots();
    if cfg.flags & 128 != 0 {
        controls::selector(roots[0]);
    }
    if !home::stable() || home::moving(&roots) {
        (&mut *ptr::addr_of_mut!(CACHE)).motion(now);
        return;
    }
    if !(&*ptr::addr_of!(CACHE)).settled(now) {
        return;
    }
    if roots.iter().enumerate().any(|(i, &v)| {
        v != 0
            && (cfg.flags & (1 << i.min(3)) != 0
                || i == 0 && cfg.flags & 32 != 0
                || i == 1 && cfg.flags & 16 != 0)
    }) {
        update(cfg, now);
    }
    let texture = if CACHE.ready && cfg.back.is_some() {
        ptr::addr_of!(SOURCE[ACTIVE]) as u32
    } else {
        0
    };
    let transparent = cfg.flags & 64 != 0;
    let mut dirty = 0;
    for (i, &p) in roots.iter().enumerate() {
        let enabled = cfg.flags & (1 << i.min(3)) != 0 && (texture != 0 || transparent);
        if apply_layer(i, if enabled { p } else { 0 }, transparent, texture) {
            dirty |= 1 << i;
        }
    }
    let parents = core::array::from_fn(|i| {
        if transparent || LAYERS[i].view != 0 {
            LAYERS[i].parent
        } else {
            0
        }
    });
    dirty |= surfaces::update(now, parents, transparent);
    if cfg.glass.is_some() && GLASS_CACHE.ready {
        dirty |= controls::update(
            roots,
            cfg.flags,
            cfg.alpha,
            GENERATION,
            &*ptr::addr_of!(GLASS.0),
        );
    }
    for i in 1..4 {
        if dirty & (1 << i) != 0 {
            home::refresh(i, roots[i]);
        }
    }
}
