//! One short-lived task owns the entire firmware client lifetime. No UI calls.
use crate::generated_symbols::SYMBOLS;
use core::{ffi::c_void, mem};

type Client = *mut c_void;
struct Connection(Client);
impl Drop for Connection {
    fn drop(&mut self) {
        unsafe {
            let destroy: unsafe extern "C" fn(Client) = mem::transmute(SYMBOLS.bt_client_destroy);
            destroy(self.0);
        }
    }
}

impl Connection {
    unsafe fn read(&self) -> Result<[u8; 64], i32> {
        let read: unsafe extern "C" fn(Client, *mut u8, u32) =
            mem::transmute(SYMBOLS.bt_local_name_get);
        let mut buf = [0xff; 64];
        read(self.0, buf.as_mut_ptr(), 64);
        let end = buf.iter().position(|&byte| byte == 0).ok_or(-5)?;
        if end == 0
            || core::str::from_utf8(&buf[..end]).map_or(true, |s| s.chars().any(char::is_control))
        {
            return Err(-5);
        }
        buf[end..].fill(0);
        Ok(buf)
    }
}

/// Save the radio's own initial value. A subsequent external rename takes
/// precedence on release. A read-back failure retains enough state to retry.
#[derive(Default)]
pub(crate) struct Lease {
    original: Option<[u8; 64]>,
    applied: Option<[u8; 64]>,
}

impl Lease {
    pub(crate) const fn new() -> Self {
        Self {
            original: None,
            applied: None,
        }
    }
    pub(crate) fn held(&self) -> bool {
        self.original.is_some()
    }

    pub(crate) unsafe fn transact(&mut self, target: Option<[u8; 64]>) -> Result<[u8; 64], i32> {
        let create: unsafe extern "C" fn() -> Client = mem::transmute(SYMBOLS.bt_client_create);
        let client = create();
        if client.is_null() {
            return Err(-19);
        }
        let conn = Connection(client);
        let current = conn.read()?;
        let Some(request) = target else {
            return Ok(current);
        };
        let restore = request[0] == 0;
        let desired = if restore {
            let Some(original) = self.original else {
                return Ok(current);
            };
            if self.applied != Some(current) {
                *self = Self::default();
                return Ok(current);
            }
            original
        } else {
            request
        };
        if desired != current {
            let set: unsafe extern "C" fn(Client, *const u8) -> i32 =
                mem::transmute(SYMBOLS.bt_local_name_set);
            if set(client, desired.as_ptr()) != 0 {
                return Err(-5);
            }
            if !restore {
                if self.applied != Some(current) {
                    self.original = Some(current);
                }
                self.applied = Some(desired);
            }
            if conn.read()? != desired {
                return Err(-5);
            }
        }
        if restore {
            *self = Self::default();
        }
        Ok(desired)
    }
}
