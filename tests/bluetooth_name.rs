#![allow(dead_code)]
use std::ffi::c_void;
use std::sync::Mutex;
static RADIO: Mutex<[u8; 64]> = Mutex::new([0; 64]);
static CLIENTS: Mutex<i32> = Mutex::new(0);
unsafe extern "C" fn create() -> *mut c_void {
    *CLIENTS.lock().unwrap() += 1;
    1usize as *mut c_void
}
unsafe extern "C" fn destroy(_: *mut c_void) {
    *CLIENTS.lock().unwrap() -= 1;
}
unsafe extern "C" fn get(_: *mut c_void, p: *mut u8, n: u32) {
    assert_eq!(n, 64);
    p.copy_from_nonoverlapping(RADIO.lock().unwrap().as_ptr(), 64);
}
unsafe extern "C" fn set(_: *mut c_void, p: *const u8) -> i32 {
    if *p == b'!' {
        return 9;
    }
    RADIO
        .lock()
        .unwrap()
        .as_mut_ptr()
        .copy_from_nonoverlapping(p, 64);
    0
}
mod generated_symbols {
    use super::*;
    pub struct Symbols {
        pub bt_client_create: unsafe extern "C" fn() -> *mut c_void,
        pub bt_client_destroy: unsafe extern "C" fn(*mut c_void),
        pub bt_local_name_get: unsafe extern "C" fn(*mut c_void, *mut u8, u32),
        pub bt_local_name_set: unsafe extern "C" fn(*mut c_void, *const u8) -> i32,
    }
    pub static SYMBOLS: Symbols = Symbols {
        bt_client_create: create,
        bt_client_destroy: destroy,
        bt_local_name_get: get,
        bt_local_name_set: set,
    };
}
#[path = "../core/src/platform/p67_local_name.rs"]
mod adapter;
fn name(c: u8) -> [u8; 64] {
    let mut b = [0; 64];
    b[0] = c;
    b
}
#[test]
fn preserve_external_changes_and_drop_clients() {
    let mut lease = adapter::Lease::default();
    unsafe {
        assert!(lease.transact(None).is_err());
        *RADIO.lock().unwrap() = name(b'A');
        assert_eq!(lease.transact(None), Ok(name(b'A')));
        assert!(lease.transact(Some(name(b'!'))).is_err());
        assert!(!lease.held());
        assert_eq!(lease.transact(Some(name(b'B'))), Ok(name(b'B')));
        assert_eq!(lease.transact(Some(name(b'C'))), Ok(name(b'C')));
        assert_eq!(lease.transact(Some([0; 64])), Ok(name(b'A')));
        assert!(!lease.held());
        lease.transact(Some(name(b'B'))).unwrap();
        *RADIO.lock().unwrap() = name(b'D');
        assert_eq!(lease.transact(Some([0; 64])), Ok(name(b'D')));
        assert_eq!(*CLIENTS.lock().unwrap(), 0);
    }
}
