//! Native application registration and lifecycle for Chaos.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, Ordering};
use crate::platform;

static REGISTERED: AtomicBool = AtomicBool::new(false);
static ACTIVE_PAGE: AtomicBool = AtomicBool::new(false);

pub const CHAOS_APP_ID: u16 = 0x4348; // "CH"

#[repr(C)]
pub struct AppDescriptor {
    pub app_id: u16,
    pub flags: u16,
    pub name: *const u8,
    pub on_create: extern "C" fn(*mut c_void),
    pub on_destroy: extern "C" fn(*mut c_void),
}

unsafe impl Sync for AppDescriptor {}

extern "C" fn chaos_on_create(root: *mut c_void) {
    ACTIVE_PAGE.store(true, Ordering::SeqCst);
    crate::homepage::mount(root);
}

extern "C" fn chaos_on_destroy(root: *mut c_void) {
    crate::homepage::unmount(root);
    ACTIVE_PAGE.store(false, Ordering::SeqCst);
}

static CHAOS_DESC: AppDescriptor = AppDescriptor {
    app_id: CHAOS_APP_ID,
    flags: 0,
    name: b"Chaos\0".as_ptr(),
    on_create: chaos_on_create,
    on_destroy: chaos_on_destroy,
};

pub fn register_chaos_app() -> i32 {
    if REGISTERED.swap(true, Ordering::SeqCst) {
        return 0;
    }
    let pages: [*const c_void; 0] = [];
    unsafe {
        let rc = platform::app_install(
            (&CHAOS_DESC as *const AppDescriptor).cast::<c_void>(),
            pages.as_ptr(),
            0,
        );
        if rc != 0 {
            return rc;
        }
        platform::app_launcher_add(CHAOS_APP_ID)
    }
}

pub fn is_page_active() -> bool {
    ACTIVE_PAGE.load(Ordering::Acquire)
}
