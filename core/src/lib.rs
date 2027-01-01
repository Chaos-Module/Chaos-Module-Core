#![no_std]

//! Chaos Core — minimal runtime for the p67-3.101.043 target.
//!
//! Phase 1 scope: register the native `Chaos` application, own its page
//! lifecycle, and render the homepage from design-exported images. Dynamic
//! business modules are a later phase; nothing here assumes how they will be
//! loaded, so a loader backend can be added without restructuring this crate.

use core::ffi::c_void;
use core::panic::PanicInfo;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};

pub mod about_data;
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
mod agreement;
pub mod app;
#[cfg(feature = "cube-intake")]
mod brightness;
pub mod components;
pub mod core_pages;
#[cfg(feature = "cube-intake")]
mod cube_abi;
#[cfg(all(feature = "cube-intake", not(chaos_lvgl8), chaos_target_generated))]
mod local_name;
#[cfg(chaos_target_generated)]
pub mod motion;
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
mod navigation;
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
mod page_transition;
#[cfg(feature = "cube-intake")]
mod screen_timeout;
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
mod scroll_indicator;
#[cfg(all(feature = "cube-intake", chaos_application_service))]
mod fps;
#[cfg(feature = "cube-intake")]
mod terminal;
// The carrier owns the session. P67 enables it from the watch settings page.
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
mod cards;
#[cfg(feature = "cube-intake")]
#[allow(dead_code)]
mod connect;
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
mod connect_ui;
#[cfg(chaos_lvgl8)]
pub mod control_n67;
#[cfg(feature = "cube-intake")]
mod cube_development;
#[cfg(feature = "cube-intake")]
mod cube_input;
#[cfg(feature = "cube-intake")]
mod cube_intake;
#[cfg(feature = "cube-intake")]
#[cfg(feature = "cube-intake")]
mod cube_management;
#[cfg(feature = "cube-intake")]
mod cube_pages;
#[cfg(feature = "cube-intake")]
#[cfg(feature = "cube-intake")]
mod cube_readouts;
#[cfg(feature = "cube-intake")]
mod cube_runtime;
#[cfg(not(chaos_target_generated))]
pub mod generated_symbols;
#[cfg(all(feature = "cube-intake", any(chaos_application_service, chaos_p65, chaos_n67)))]
mod local_record;
#[cfg(feature = "cube-intake")]
mod motion_gallery;
#[cfg(all(feature = "cube-intake", any(chaos_surface_services, chaos_p65)))]
mod transition_runtime;
#[cfg(chaos_target_generated)]
pub mod generated_symbols {
    include!(concat!(env!("CHAOS_BINDINGS_DIR"), "/symbols.rs"));
}
#[cfg(not(chaos_target_generated))]
pub mod generated_identity;
#[cfg(chaos_target_generated)]
pub mod generated_identity {
    include!(concat!(env!("CHAOS_BINDINGS_DIR"), "/identity.rs"));
}
#[cfg(feature = "cube-intake")]
pub mod homepage;
#[cfg(not(feature = "cube-intake"))]
#[path = "homepage_legacy.rs"]
pub mod homepage;
pub mod io;
pub mod mem;
pub mod metrics;
pub mod modules;
#[cfg(feature = "p2-probe")]
mod p2_probe;
#[cfg(not(chaos_lvgl8))]
pub mod platform;
#[cfg(chaos_lvgl8)]
#[path = "platform_lvgl8.rs"]
pub mod platform;
#[cfg(feature = "p2-probe")]
mod plugin_files;
#[cfg(feature = "p2-probe")]
mod plugin_pages;
#[cfg_attr(chaos_p65, path = "platform/p65_settings.rs")]
pub mod settings_entry;
pub mod touch_palm;
pub mod ui;

/// Enter Chaos after a successful injection when its launcher row was
/// requested. The app id is selected during registration, so Core performs
/// this hand-off after both the registry record and launcher row are valid.
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub(crate) fn enter_chaos_if_published() {
    if app::registered() && app::launcher_published() && app::app_id() != 0 {
        unsafe {
            platform::activity_page_goto((u32::from(app::app_id())) << 16, 0, 0, 0);
        }
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    // A panic inside a loaded module cannot unwind into the firmware: the only
    // safe response is to stop this thread's work and leave the UI thread alone.
    unsafe {
        metrics::fs_write_file(b"/data/chaos/panic.state\0".as_ptr(), b"Rust panic\n");
    }
    loop {}
}

#[cfg(not(chaos_lvgl8))]
static REGISTER_TIMER: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
// Covers the interval before the UI timer is published as well as the
// lifetime of the services that are started after successful registration.
#[cfg(not(chaos_lvgl8))]
static REGISTRATION_STARTED: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

#[cfg(not(chaos_lvgl8))]
fn report_registration(state: &[u8]) -> bool {
    unsafe { metrics::fs_write_file(b"/data/chaos/core-registration.state\0".as_ptr(), state) }
}

/// Register from an LVGL timer, never from `insmod`'s init thread.
///
/// `app_install` allocates and splices into the app registry, and `app_lookup`
/// walks it. The old supervisor's notes are blunt about this: registration has
/// to run on the UI thread, and doing it from a write/init context corrupts the
/// heap badly enough to take the system down on the next watchface switch.
/// `insmod` runs init on the module loader thread, which is exactly the wrong
/// place — hence the timer.
#[cfg(not(chaos_lvgl8))]
extern "C" fn register_on_ui_thread(timer: *mut c_void) {
    if timer.is_null()
        || REGISTER_TIMER
            .compare_exchange(timer, ptr::null_mut(), Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return;
    }
    unsafe { platform::lv_timer_del(timer) };
    let result = app::register();
    report_registration(match result {
        0 => b"registered\n",
        -2 => b"app_ids_occupied\n",
        -3 => b"page_rejected\n",
        _ => b"registration_rejected\n",
    });
    if result == 0 {
        #[cfg(all(feature = "cube-intake", any(chaos_application_service, chaos_p65, chaos_n67)))]
        unsafe {
            platform::about::install_shortcut();
        }
        unsafe { schedule_settings_entry() };
        #[cfg(not(chaos_lvgl8))]
        touch_palm::restore();
        #[cfg(feature = "p2-probe")]
        unsafe {
            p2_probe::start()
        };
        #[cfg(feature = "cube-intake")]
        cube_intake::start();
        #[cfg(all(feature = "cube-intake", chaos_target_generated))]
        enter_chaos_if_published();
    } else if matches!(result, -1 | -2) {
        // No record was published. Allow an explicit retry once the registry
        // has room. A partially retained descriptor must not be submitted again.
        REGISTRATION_STARTED.store(false, Ordering::Release);
        #[cfg(all(feature = "cube-intake", chaos_target_generated))]
        cube_intake::finish_initialization();
    }
}

static SETTINGS_TIMER: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

fn stop_settings_timer(timer: *mut c_void) {
    if SETTINGS_TIMER
        .compare_exchange(timer, ptr::null_mut(), Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        unsafe { platform::lv_timer_del(timer) };
    }
}

/// The settings page rebuilds itself as it becomes visible, so installing the
/// extra row waits for a stable list without a deadline. Opening settings may
/// happen long after loading Core; a temporary rebuild must not lose the row.
extern "C" fn install_settings_entry(timer: *mut c_void) {
    if timer.is_null() || timer != SETTINGS_TIMER.load(Ordering::Acquire) {
        return;
    }
    #[cfg(not(chaos_p65))]
    settings_entry::trace_step(1, b"01 config-read\n");
    // The loader writes this file from the "注入到设置" switch. No file means
    // the user has not asked for the row, so leave the settings page alone.
    if !unsafe { settings_entry::enabled() } {
        stop_settings_timer(timer);
        return;
    }
    let rc = unsafe { settings_entry::install() };
    #[cfg(any(chaos_p67_v4, chaos_p65))]
    if rc == -304 {
        return;
    }
    #[cfg(not(chaos_p65))]
    settings_entry::trace_step(64, b"07 install-returned\n");
    // Report the outcome where the loader's log page can read it. Without this
    // a refused injection looks exactly like one the user never asked for.
    report_settings_state(rc);
    #[cfg(not(chaos_p65))]
    settings_entry::trace_step(128, b"08 state-written\n");
    // -301: the vtable is not what we expect on this firmware — never retry.
    // -303: the page is mid-rebuild — retry next tick.
    if !settings_entry::retry_after(rc) {
        stop_settings_timer(timer);
    }
}

const STATE_PATH: &[u8] = b"/data/chaos/settings.state\0";
static REPORTED_SETTINGS_STATE: core::sync::atomic::AtomicU8 =
    core::sync::atomic::AtomicU8::new(255);

fn report_settings_state(rc: i32) {
    // 0 ok, 1 vtable mismatch, 2 page mid-rebuild, 3 not registered, 9 other
    let code: u8 = match rc {
        0 => 0,
        -301 => 1,
        -303 => 2,
        -102 => 3,
        _ => 9,
    };
    // A rebuild can last arbitrarily long. Persist transitions rather than
    // rewriting flash on every retry tick; retry a failed write next time.
    if REPORTED_SETTINGS_STATE.load(Ordering::Acquire) == code {
        return;
    }
    unsafe {
        if crate::metrics::fs_write_file(STATE_PATH.as_ptr(), &[code]) {
            REPORTED_SETTINGS_STATE.store(code, Ordering::Release);
        }
    }
}

unsafe fn schedule_settings_entry() {
    let timer = platform::lv_timer_create(install_settings_entry, 400, ptr::null_mut());
    SETTINGS_TIMER.store(timer, Ordering::Release);
}

/// Never touch the application registry on the loader thread. A negative
/// result allows modlib to release this image, so it must leave no callback.
#[cfg(not(chaos_lvgl8))]
fn schedule_registration() -> i32 {
    if !platform::identity::boot_target_matches() {
        return -19;
    }
    if REGISTRATION_STARTED.swap(true, Ordering::AcqRel) {
        return 0;
    }
    #[cfg(all(chaos_p65, feature = "cube-intake"))]
    if !platform::watch_display::select_project() {
        report_registration(b"invalid_installer_slot\n");
        REGISTRATION_STARTED.store(false, Ordering::Release);
        return -22;
    }
    #[cfg(feature = "p2-probe")]
    chaos_module_resource_monitor::chaos_module_init();
    if !report_registration(b"waiting_ui\n") && cfg!(chaos_elf_entry) {
        REGISTRATION_STARTED.store(false, Ordering::Release);
        return -5;
    }
    #[cfg(all(feature = "cube-intake", chaos_target_generated))]
    cube_intake::restore_agreement();
    #[cfg(all(feature = "cube-intake", chaos_target_generated))]
    cube_intake::arm_initialization();
    unsafe {
        // The 043 installer already awaits the UI receipt. Ask for the next
        // display turn without registering from the loader task itself.
        let period = if cfg!(chaos_application_service) {
            16
        } else {
            50
        };
        let timer = platform::lv_timer_create(register_on_ui_thread, period, ptr::null_mut());
        if timer.is_null() {
            report_registration(b"timer_unavailable\n");
            REGISTRATION_STARTED.store(false, Ordering::Release);
            return -12;
        }
        REGISTER_TIMER.store(timer, Ordering::Release);
    }
    0
}

#[cfg(chaos_elf_entry)]
#[no_mangle]
pub extern "C" fn chaos_core_init(info: *mut c_void) -> i32 {
    if info.is_null() {
        return -22;
    }
    schedule_registration()
}

#[cfg(not(any(chaos_lvgl8, chaos_elf_entry)))]
#[no_mangle]
pub extern "C" fn chaos_core_init() {
    let _ = schedule_registration();
}

#[cfg(chaos_lvgl8)]
#[no_mangle]
pub extern "C" fn chaos_core_init() {
    let _ = control_n67::chaos_n67_load();
}

#[cfg(not(chaos_elf_entry))]
#[used]
#[link_section = ".init_array"]
static INIT_ARRAY: extern "C" fn() = chaos_core_init;
