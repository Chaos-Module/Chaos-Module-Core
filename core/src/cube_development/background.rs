//! Host-owned dial thumbnails and native launcher lifetime. The Cube owns
//! the filtering policy, settings and user-facing controls.
use crate::{
    components, cube_runtime,
    platform::{self, p67_display as display},
};
use core::{
    ffi::c_void,
    mem,
    ptr::{self, null_mut},
};
pub(crate) type Filter = unsafe extern "C" fn(*mut u8, u32, u32) -> i32;
struct Registration {
    owner: u32,
    filter: Filter,
    interval: u32,
    last: u32,
    ready: bool,
}
static mut SERVICE: Option<Registration> = None;
static mut VIEW: *mut c_void = null_mut();
static mut PARENT: *mut c_void = null_mut();
// Stable addresses for outstanding draw commands, even if the Cube stops.
static mut PIXELS: [u32; 84 * 120] = [0; 84 * 120];
static mut SOURCE: [u32; 6] = [0; 6];

unsafe extern "C" fn gone(ev: *mut c_void) {
    if platform::motion_event_object(ev) == VIEW {
        VIEW = null_mut();
        PARENT = null_mut();
    }
}
unsafe fn detach() {
    let view = VIEW;
    VIEW = null_mut();
    PARENT = null_mut();
    if !view.is_null() {
        crate::motion::forget_tree(view);
        platform::lvx_object_delete(view);
    }
}
pub(crate) extern "C" fn register(owner: u32, filter: Option<Filter>, interval: u32) -> i32 {
    unsafe {
        if !cube_runtime::service_owner(owner) {
            return -13;
        }
        if (&*ptr::addr_of!(SERVICE))
            .as_ref()
            .is_some_and(|v| v.owner != owner)
        {
            return -16;
        }
        if let Some(f) = filter {
            if !cube_runtime::valid_handler(owner, f as usize) {
                return -13;
            }
            if interval != 0 && !(500..=5000).contains(&interval) {
                return -22;
            }
        }
        detach();
        SERVICE = filter.map(|f| Registration {
            owner,
            filter: f,
            interval,
            last: 0,
            ready: false,
        });
        0
    }
}
pub(crate) unsafe fn tick() {
    let Some(service) = (&mut *ptr::addr_of_mut!(SERVICE)).as_mut() else {
        return;
    };
    if !cube_runtime::live_owner(service.owner) {
        detach();
        SERVICE = None;
        return;
    }
    if display::power() != 2 {
        return;
    }
    let Some(ms) = platform::motion_milliseconds() else {
        return;
    };
    if display::showing_dial() {
        if !VIEW.is_null() {
            detach();
            service.last = ms;
            return;
        }
        let period = if service.ready {
            service.interval
        } else {
            1000
        };
        if period == 0 || ms.wrapping_sub(service.last) < period {
            return;
        }
        service.last = ms;
        let pixels = ptr::addr_of_mut!(PIXELS);
        service.ready = false;
        if !display::thumbnail(&mut *pixels) {
            return;
        }
        if (service.filter)(pixels.cast(), 84, 120) != 0 {
            return;
        }
        let invalidate: unsafe extern "C" fn(*const c_void) =
            mem::transmute(crate::generated_symbols::SYMBOLS.image_cache_drop);
        invalidate(ptr::addr_of!(SOURCE).cast());
        SOURCE = [
            0x1019,
            480u32 / 4 << 16 | 84,
            84 * 4,
            84 * 120 * 4,
            pixels as u32,
            0,
        ];
        service.ready = true;
        return;
    }
    if !service.ready {
        return;
    }
    let parent = display::launcher_root();
    if parent != PARENT {
        detach();
    }
    if parent.is_null() || !VIEW.is_null() {
        return;
    }
    let view = (components::image_backend().create)(parent, ptr::addr_of!(SOURCE).cast());
    if view.is_null() {
        return;
    }
    VIEW = view;
    PARENT = parent;
    platform::lv_obj_add_event_cb(view, gone as *const () as *const c_void, 0x23, null_mut());
    display::fit_backdrop(view);
}
