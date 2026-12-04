#![no_std]

//! Experimental P2 ABI. Each loaded module receives a versioned host table.
//! Calls are synchronous on the Core UI owner. Buffers are borrowed only for
//! the duration of each call, and Rust data types never cross the ABI boundary.

use core::{ffi::c_void, mem, str};

pub const ABI_VERSION: u32 = 2;
pub const MAX_ID: usize = 31;
pub const MAX_TEXT: usize = 192;

pub const INVALID: i32 = -22;
pub const UNAVAILABLE: i32 = -19;
pub const NO_SPACE: i32 = -28;
pub const ABI_MISMATCH: i32 = -71;
pub const RESTART_REQUIRED: i32 = -16;

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Header {
    pub size: u32,
    pub abi: u32,
}

impl Header {
    pub const fn for_type<T>() -> Self {
        Self {
            size: mem::size_of::<T>() as u32,
            abi: ABI_VERSION,
        }
    }

    pub const fn accepts<T>(self) -> bool {
        self.abi == ABI_VERSION && self.size >= mem::size_of::<T>() as u32
    }
}

#[derive(Clone, Copy)]
#[repr(u32)]
pub enum IdentityField {
    Model = 1,
    Firmware = 2,
}

pub type ReadIdentity = unsafe extern "C" fn(*mut c_void, u32, *mut u8, u32) -> i32;
pub type PublishText = unsafe extern "C" fn(*mut c_void, *const u8, u32) -> i32;

#[repr(C)]
pub struct ApiTable {
    pub header: Header,
    /// Returns the number of UTF-8 bytes, with no NUL terminator, or a negative status.
    pub read_identity: Option<ReadIdentity>,
    /// Copies the supplied UTF-8 into storage owned by the calling module's host slot.
    pub publish_text: Option<PublishText>,
}

pub type Activate = unsafe extern "C" fn(*const ApiTable, *mut c_void) -> i32;
/// Called once after each activation attempt that ends or is rolled back.
/// Returns zero only after the module no longer uses any package resources.
/// A failed normal deactivation must leave the running function usable.
pub type Deactivate = unsafe extern "C" fn() -> i32;

/// Returned from the independent image's entry point. Core validates the header
/// and ID before retaining the callbacks while the image is resident.
#[repr(C)]
pub struct ModuleDescriptor {
    pub header: Header,
    pub id: [u8; MAX_ID + 1],
    pub activate: Option<Activate>,
    pub deactivate: Option<Deactivate>,
}

impl ModuleDescriptor {
    pub const fn new(id: &str, activate: Activate, deactivate: Deactivate) -> Self {
        let id = id.as_bytes();
        assert!(valid_id(id));
        let mut stored = [0; MAX_ID + 1];
        let mut i = 0;
        while i < id.len() {
            stored[i] = id[i];
            i += 1;
        }
        Self {
            header: Header::for_type::<Self>(),
            id: stored,
            activate: Some(activate),
            deactivate: Some(deactivate),
        }
    }

    pub fn validated_id(&self) -> Option<&str> {
        let end = self.id.iter().position(|&byte| byte == 0)?;
        if !valid_id(&self.id[..end]) || self.id[end..].iter().any(|&byte| byte != 0) {
            return None;
        }
        str::from_utf8(&self.id[..end]).ok()
    }
}

const fn valid_id(id: &[u8]) -> bool {
    if id.is_empty() || id.len() > MAX_ID || !id[0].is_ascii_lowercase() {
        return false;
    }
    let mut i = 1;
    while i < id.len() {
        let byte = id[i];
        if !(byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_') {
            return false;
        }
        i += 1;
    }
    true
}

/// Borrow of the host services for one activation call.
pub struct Host<'a> {
    api: &'a ApiTable,
    context: *mut c_void,
}

impl<'a> Host<'a> {
    /// # Safety
    /// `api` must point to an aligned, readable ABI header and, when that header
    /// advertises this table, a full valid `ApiTable`. Both pointers must come
    /// from the same host activation call. The borrow cannot outlive that call.
    pub unsafe fn from_raw(api: *const ApiTable, context: *mut c_void) -> Result<Self, i32> {
        if api.is_null() || !api.is_aligned() || context.is_null() {
            return Err(INVALID);
        }
        if !unsafe { api.cast::<Header>().read() }.accepts::<ApiTable>() {
            return Err(ABI_MISMATCH);
        }
        Ok(Self {
            api: unsafe { &*api },
            context,
        })
    }

    pub fn read_identity<'b>(
        &self,
        field: IdentityField,
        out: &'b mut [u8],
    ) -> Result<&'b str, i32> {
        let read = self.api.read_identity.ok_or(UNAVAILABLE)?;
        if out.is_empty() || out.len() > MAX_TEXT {
            return Err(INVALID);
        }
        let length = unsafe {
            read(
                self.context,
                field as u32,
                out.as_mut_ptr(),
                out.len() as u32,
            )
        };
        if length < 0 {
            return Err(length);
        }
        let text = out.get(..length as usize).ok_or(INVALID)?;
        if text.contains(&0) {
            return Err(INVALID);
        }
        str::from_utf8(text).map_err(|_| INVALID)
    }

    pub fn publish_text(&self, text: &str) -> Result<(), i32> {
        let publish = self.api.publish_text.ok_or(UNAVAILABLE)?;
        if text.is_empty() || text.len() > MAX_TEXT || text.as_bytes().contains(&0) {
            return Err(INVALID);
        }
        let status = unsafe { publish(self.context, text.as_ptr(), text.len() as u32) };
        if status == 0 {
            Ok(())
        } else {
            Err(status)
        }
    }
}

#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(mem::size_of::<Header>() == 8);
    assert!(mem::size_of::<ApiTable>() == 16);
    assert!(mem::size_of::<ModuleDescriptor>() == 48);
};
