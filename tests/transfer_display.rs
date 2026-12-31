#![allow(static_mut_refs)]
use std::ffi::c_void;
mod generated_symbols {
    pub struct Bindings {
        pub screen_session_create: usize,
        pub screen_session_destroy: usize,
        pub screen_session_start: usize,
        pub screen_session_set_keepon: usize,
    }
    pub static mut SYMBOLS: Bindings = Bindings {
        screen_session_create: 0, screen_session_destroy: 0,
        screen_session_start: 0, screen_session_set_keepon: 0,
    };
}
mod platform {
    pub mod p67_proxy {
        pub static mut NOW: Option<u64> = None;
        pub fn monotonic_ms() -> Option<u64> { unsafe { NOW } }
    }
}
#[path="../core/src/screen_timeout/transfer.rs"] mod transfer;
static mut ACTIONS: Vec<u32> = Vec::new();
unsafe extern "C" fn create(_: *const u8) -> *mut c_void {
    ACTIONS.push(1);
    1 as *mut c_void
}
unsafe extern "C" fn configure(_: *mut c_void, value: u32) { ACTIONS.push(3-value); }
unsafe extern "C" fn destroy(_: *mut c_void) { ACTIONS.push(4); }
#[test]
fn lease_renews_on_writes_and_cannot_outlast_stalls_or_lost_clock() {
    use platform::p67_proxy::NOW;
    use transfer::{publish, tick};
    unsafe {
        generated_symbols::SYMBOLS = generated_symbols::Bindings {
            screen_session_create: create as *const () as usize,
            screen_session_destroy: destroy as *const () as usize,
            screen_session_start: configure as *const () as usize,
            screen_session_set_keepon: configure as *const () as usize,
        };
        NOW=Some(8); tick(); assert!(ACTIONS.is_empty());
        publish(Some(8)); tick(); tick();
        NOW=Some(14000); publish(Some(14000)); tick();
        NOW=Some(28999); tick(); assert_eq!(ACTIONS, [1,2,3]);
        NOW=Some(29000); tick(); tick(); assert_eq!(ACTIONS, [1,2,3,4]);
        NOW=Some(1<<32); publish(Some(u32::MAX-50)); tick();
        publish(None); tick();
        publish(Some(0)); tick(); NOW=None; tick();
        assert_eq!(ACTIONS, [1,2,3,4,1,2,3,4,1,2,3,4]);
        use transfer::{begin_initialization, finish_initialization};
        ACTIONS.clear();
        NOW = Some(1000);
        begin_initialization();
        tick();
        assert_eq!(ACTIONS, [1, 2, 3]);
        finish_initialization();
        NOW = Some(1000 + 14_999);
        tick();
        assert_eq!(ACTIONS, [1, 2, 3]);
        NOW = Some(1000 + 15_000);
        tick();
        assert_eq!(ACTIONS, [1, 2, 3, 4]);
    }
}
