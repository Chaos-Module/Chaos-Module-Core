//! Host regression: execute the production registration and lifecycle code.
//! rustc --edition=2021 --test tests/app_registration.rs -o /tmp/chaos-app-tests
#![allow(dead_code)]
#![cfg_attr(target_os = "none", no_std)]

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[path = "../core/src/app.rs"]
mod app;

mod io {
    pub unsafe fn chaos_fs_read(path: *const u8, _: *mut u8, size: u32) -> i32 {
        assert_eq!(core::ffi::CStr::from_ptr(path.cast()).to_bytes(), b"/data/chaos/launcher.cfg");
        assert_eq!(size, 2);
        -1 // Existing installs without the switch retain their launcher icon.
    }
}

mod core_pages {
    use super::*;
    pub const SETTINGS_ID:u16=1;
    pub const ABOUT_ID:u16=2;
    pub const TOOLS_ID:u16=3;
    pub extern "C" fn on_create(_: *mut c_void,_:*mut c_void,_:*mut c_void)->i32 {0}
    pub extern "C" fn on_resume(_: *mut c_void)->i32 {0}
    pub extern "C" fn on_pause(_: *mut c_void)->i32 {0}
    pub extern "C" fn on_destroy(_: *mut c_void)->i32 {0}
}

const EXPECTED: u16 = if cfg!(chaos_n67) { 0x4f } else { 0xc8 };
static INSTALLED: AtomicBool = AtomicBool::new(false);
static ACCEPT_INSTALL: AtomicBool = AtomicBool::new(false);
static INSTALL_CALLS: AtomicUsize = AtomicUsize::new(0);
static LAUNCHER_CALLS: AtomicUsize = AtomicUsize::new(0);
static MOUNTS: AtomicUsize = AtomicUsize::new(0);
static UNMOUNTS: AtomicUsize = AtomicUsize::new(0);

mod platform {
    use super::*;

    pub unsafe fn app_lookup(id: u32) -> *mut c_void {
        // The preferred ID belongs to another app. Never reuse its entry.
        if id == 0xcd || id == 0x50
            || ((0x4d..=0x4f).contains(&id) && !ACCEPT_INSTALL.load(Ordering::SeqCst))
            || (id == EXPECTED as u32 && INSTALLED.load(Ordering::SeqCst)) {
            core::ptr::dangling_mut()
        } else {
            core::ptr::null_mut()
        }
    }

    // Deliberately void, matching the recovered firmware contract.
    pub unsafe fn app_install(desc: *const c_void, pages: *const *const c_void, count: u32) {
        INSTALL_CALLS.fetch_add(1, Ordering::SeqCst);
        assert_eq!(count, 4);
        let desc = &*desc.cast::<app::LauncherAppDescriptor>();
        let page = &*(*pages).cast::<app::FirmwarePageDescriptor>();
        assert_eq!(desc.app_id, if ACCEPT_INSTALL.load(Ordering::SeqCst) { EXPECTED } else { 0xc8 });
        assert_eq!(page.app_id, desc.app_id);
        assert_eq!(page.page_id, 0);
        #[cfg(chaos_p67_v4)]
        {
            assert!(desc.registry_owner.is_null() && desc.page_registry.is_null());
            let title: extern "C" fn(*const app::LauncherAppDescriptor) -> *const u8 =
                core::mem::transmute(desc.launcher_metadata_callback);
            assert_eq!(core::ffi::CStr::from_ptr(title(desc).cast()).to_bytes(), b"Chaos");
            assert!(page.after_create.is_none() && page.runtime_tail == [0; 44]);
        }
        for index in 1..4 {
            let item=&*(*pages.add(index)).cast::<app::FirmwarePageDescriptor>();
            assert_eq!(item.page_id,index as u16);
            assert_eq!(item.app_id,desc.app_id);
            assert!(item.on_create.is_some() && item.on_resume.is_some() && item.on_ui_destroy.is_some());
        }
        INSTALLED.store(ACCEPT_INSTALL.load(Ordering::SeqCst), Ordering::SeqCst);
    }

    pub unsafe fn app_launcher_add(id: u16) {
        assert_eq!(id, EXPECTED);
        assert!(INSTALLED.load(Ordering::SeqCst));
        LAUNCHER_CALLS.fetch_add(1, Ordering::SeqCst);
    }
}

mod homepage {
    use super::*;
    pub unsafe fn mount(root: *mut c_void) {
        assert_eq!(root, core::ptr::dangling_mut());
        MOUNTS.fetch_add(1, Ordering::SeqCst);
    }
    pub unsafe fn resume() {}
    pub unsafe fn pause() {}
    pub unsafe fn unmount() { UNMOUNTS.fetch_add(1, Ordering::SeqCst); }
}

#[test]
fn registration_acknowledgement_and_page_lifetime() {
    #[cfg(chaos_n67)]
    {
        let candidates = app::APP_ID_CANDIDATES;
        assert!(candidates[..4].iter().all(|&id| (1..=0x51).contains(&id) && id != 0x2d));
        assert_eq!(&candidates[4..], &[0xcd, 0xc8, 0xce, 0xcf]);
    }
    // A refused installation must not publish registration or add a launcher row.
    assert_eq!(app::register(), -1);
    assert!(!app::registered());
    assert_eq!(app::app_id(), 0);
    assert_eq!(LAUNCHER_CALLS.load(Ordering::SeqCst), 0);

    ACCEPT_INSTALL.store(true, Ordering::SeqCst);
    assert_eq!(app::register(), 0);
    assert!(app::registered());
    assert_eq!(app::app_id(), EXPECTED);
    assert_eq!(app::register(), 0);
    assert_eq!(INSTALL_CALLS.load(Ordering::SeqCst), 2);
    assert_eq!(LAUNCHER_CALLS.load(Ordering::SeqCst), 1);

    let page = unsafe { &*app::page_descriptor().cast::<app::FirmwarePageDescriptor>() };
    let descriptor = core::ptr::from_ref(page).cast_mut().cast::<c_void>();
    let root = core::ptr::dangling_mut();
    for expected in 1..=2 {
        page.on_create.unwrap()(descriptor, root, core::ptr::null_mut());
        assert!(app::page_is_live());
        assert_eq!(MOUNTS.load(Ordering::SeqCst), expected - 1);
        page.on_resume.unwrap()(descriptor);
        page.on_resume.unwrap()(descriptor);
        assert_eq!(MOUNTS.load(Ordering::SeqCst), expected);
        page.on_ui_destroy.unwrap()(descriptor);
        assert!(!app::page_is_live());
        assert_eq!(UNMOUNTS.load(Ordering::SeqCst), expected);
        page.on_resume.unwrap()(descriptor);
        assert_eq!(MOUNTS.load(Ordering::SeqCst), expected);
    }
}
