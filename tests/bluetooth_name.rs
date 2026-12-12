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
pub(crate) mod adapter;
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
        use platform::native_modules::finish;
        let mut out = [0; 64];
        assert_eq!(local_name::snapshot(7, out.as_mut_ptr()), -11);
        assert_eq!(local_name::request(8, b"wrong"), -16);
        finish();
        assert_eq!(local_name::poll(), Some(7));
        assert_eq!(local_name::snapshot(7, out.as_mut_ptr()), 1);
        assert_eq!(out[0], b'D');
        assert_eq!(local_name::request(7, b"bad\n"), -22);
        assert_eq!(local_name::request(7, &[b'a'; 32]), -22);
        assert_eq!(local_name::request(7, b"T"), 0);
        assert_eq!(local_name::release(7), None);
        finish();
        assert_eq!(local_name::poll(), Some(7));
        assert_eq!(*RADIO.lock().unwrap(), name(b'T'));
        assert_eq!(local_name::release(7), None);
        finish();
        assert_eq!(local_name::poll(), Some(7));
        assert_eq!(local_name::release(7), Some(true));
        assert_eq!(*RADIO.lock().unwrap(), name(b'D'));
        assert_eq!(*CLIENTS.lock().unwrap(), 0);
    }
}

mod platform {
    pub(crate) use super::adapter as p67_local_name;
    pub mod native_modules {
        use std::sync::Mutex;
        type Entry = extern "C" fn(i32, *mut *mut u8) -> i32;
        static TASK: Mutex<Option<Entry>> = Mutex::new(None);
        pub unsafe fn spawn(name: &[u8], entry: Entry) -> i32 {
            assert_eq!(name, b"chaos.name\0");
            assert!(TASK.lock().unwrap().replace(entry).is_none());
            1
        }
        pub fn finish() {
            let entry = TASK.lock().unwrap().take().unwrap();
            assert_eq!(entry(0, std::ptr::null_mut()), 0);
        }
    }
}
#[path = "../core/src/local_name.rs"]
mod local_name;
