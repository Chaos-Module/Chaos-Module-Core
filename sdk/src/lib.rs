#![no_std]

//! Experimental P2 ABI. Each loaded module receives a versioned host table.
//! Calls are synchronous on the Core UI owner. Buffers are borrowed only for
//! the duration of each call, and Rust data types never cross the ABI boundary.

use core::{ffi::c_void, marker::PhantomData, mem, str};

pub mod cube;

pub const ABI_VERSION: u32 = 2;
pub const MAX_ID: usize = 31;
pub const MAX_TEXT: usize = 192;
pub const DIRECTORY_PAGE_SIZE: usize = 8;
pub const DIRECTORY_NAME_BYTES: usize = 97;
/// Maximum byte length below /data, excluding its prefix and the NUL.
pub const DATA_RELATIVE_PATH_BYTES: usize = 249;
pub const MAX_PAGE_TITLE: usize = 63;
pub const ENTRY_OTHER: u8 = 0;
pub const ENTRY_DIRECTORY: u8 = 1;
pub const ENTRY_FILE: u8 = 2;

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

#[derive(Clone, Copy)]
#[repr(C)]
pub struct DirectoryEntry {
    pub kind: u8,
    /// Raw filesystem name bytes up to the first NUL.
    pub name: [u8; DIRECTORY_NAME_BYTES],
}

impl DirectoryEntry {
    pub const EMPTY: Self = Self {
        kind: ENTRY_OTHER,
        name: [0; DIRECTORY_NAME_BYTES],
    };

    pub fn name_bytes(&self) -> Option<&[u8]> {
        let end = self.name.iter().position(|&byte| byte == 0)?;
        (end > 0).then_some(&self.name[..end])
    }
}

pub type ReadDataDirectory = unsafe extern "C" fn(*mut c_void, u32, *mut DirectoryEntry, u32) -> i32;

/// Optional ABI 2 host extension. `base.header.size` advertises the full size.
#[repr(C)]
pub struct DirectoryApiTable {
    pub base: ApiTable,
    /// Reads a page of /data, skipping dot entries, in filesystem order.
    pub read_data_directory: Option<ReadDataDirectory>,
}

/// UI owner invokes render on each page mount and close before destroying its
/// objects. `ui` is the separate versioned chaos-ui PluginUi table. A module
/// must never retain the activation context, or use UI from a worker thread.
pub type RenderPage = unsafe extern "C" fn(ui: *const c_void, root: *mut c_void) -> i32;
pub type ClosePage = unsafe extern "C" fn();
pub type RegisterPage = unsafe extern "C" fn(*mut c_void, *const u8, u32,
    Option<RenderPage>, Option<ClosePage>) -> i32;

/// Optional ABI 2 suffix after the directory extension; existing ABI 2 modules
/// continue to use the unchanged prefix.
#[repr(C)]
pub struct UiApiTable {
    pub directory: DirectoryApiTable,
    pub register_page: Option<RegisterPage>,
}

/// Context-free root directory reader for a mounted page on the UI owner.
pub type ReadPageDirectory = unsafe extern "C" fn(u32, *mut DirectoryEntry, u32) -> i32;

#[repr(C)]
pub struct PageDirectoryApiTable {
    pub ui: UiApiTable,
    pub read_page_directory: Option<ReadPageDirectory>,
}

pub type ReadPageDirectoryAt =
    unsafe extern "C" fn(*const u8, u32, u32, *mut DirectoryEntry, u32) -> i32;

/// Optional ABI 2 suffix. Paths are relative to /data and passed as raw bytes.
#[repr(C)]
pub struct PageDirectoryPathApiTable {
    pub directory: PageDirectoryApiTable,
    pub read_page_directory_at: Option<ReadPageDirectoryAt>,
}

/// A read-only service that can outlive the activation borrow. It can only
/// be used by callbacks on the module's current page.
#[derive(Clone, Copy)]
pub struct PageDirectoryReader {
    read: ReadPageDirectory,
    read_at: Option<ReadPageDirectoryAt>,
    _owner: PhantomData<*mut ()>,
}

impl PageDirectoryReader {
    /// # Safety
    /// Call on the module's UI owner while its page is mounted.
    pub unsafe fn read_data_directory(
        &self,
        offset: u32,
        rows: &mut [DirectoryEntry],
    ) -> Result<usize, i32> {
        let capacity = directory_capacity(rows)?;
        let count = unsafe { (self.read)(offset, rows.as_mut_ptr(), capacity) };
        directory_count(count, capacity)
    }

    pub fn supports_subdirectories(&self) -> bool {
        self.read_at.is_some()
    }

    /// An empty path reads /data. Otherwise, every component names a direct
    /// child of the preceding directory.
    ///
    /// # Safety
    /// Call on the module's UI owner while its page is mounted.
    pub unsafe fn read_directory(
        &self,
        path: &[u8],
        offset: u32,
        rows: &mut [DirectoryEntry],
    ) -> Result<usize, i32> {
        if path.is_empty() {
            return unsafe { self.read_data_directory(offset, rows) };
        }
        if !valid_data_relative_path(path) {
            return Err(INVALID);
        }
        let capacity = directory_capacity(rows)?;
        let read = self.read_at.ok_or(UNAVAILABLE)?;
        let count = unsafe {
            read(path.as_ptr(), path.len() as u32, offset, rows.as_mut_ptr(), capacity)
        };
        directory_count(count, capacity)
    }
}

pub fn valid_directory_component(name: &[u8]) -> bool {
    !name.is_empty()
        && name.len() < DIRECTORY_NAME_BYTES
        && name != b"."
        && name != b".."
        && !name.iter().any(|byte| *byte == b'/' || byte.is_ascii_control())
}

pub fn valid_data_relative_path(path: &[u8]) -> bool {
    path.len() <= DATA_RELATIVE_PATH_BYTES
        && path.split(|&byte| byte == b'/').all(valid_directory_component)
}

#[derive(Clone, Copy)]
pub struct PageRegistration {
    pub title: [u8; MAX_PAGE_TITLE + 1],
    pub render: RenderPage,
    pub close: ClosePage,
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
    read_data_directory: Option<ReadDataDirectory>,
    register_page: Option<RegisterPage>,
    read_page_directory: Option<ReadPageDirectory>,
    read_page_directory_at: Option<ReadPageDirectoryAt>,
}

impl<'a> Host<'a> {
    /// # Safety
    /// `api` must point to an aligned, readable ABI header and, when that header
    /// advertises a supported table size, that full table with valid fields.
    /// Both pointers must come from the same host activation call. The borrow
    /// cannot outlive that call.
    pub unsafe fn from_raw(api: *const ApiTable, context: *mut c_void) -> Result<Self, i32> {
        if api.is_null() || !api.is_aligned() || context.is_null() {
            return Err(INVALID);
        }
        let header = unsafe { api.cast::<Header>().read() };
        if !header.accepts::<ApiTable>() {
            return Err(ABI_MISMATCH);
        }
        let read_data_directory = if header.accepts::<DirectoryApiTable>() {
            unsafe { (*api.cast::<DirectoryApiTable>()).read_data_directory }
        } else {
            None
        };
        Ok(Self {
            api: unsafe { &*api },
            context,
            read_data_directory,
            register_page: if header.accepts::<UiApiTable>() {
                unsafe { (*api.cast::<UiApiTable>()).register_page }
            } else { None },
            read_page_directory: if header.accepts::<PageDirectoryApiTable>() {
                unsafe { (*api.cast::<PageDirectoryApiTable>()).read_page_directory }
            } else {
                None
            },
            read_page_directory_at: if header.accepts::<PageDirectoryPathApiTable>() {
                unsafe { (*api.cast::<PageDirectoryPathApiTable>()).read_page_directory_at }
            } else {
                None
            },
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

    /// Registers one page for this activation. Title is copied by Core; code
    /// stays resident. Page close must clear every cached object/backend handle.
    pub fn register_page(&self, title: &str, render: RenderPage, close: ClosePage) -> Result<(), i32> {
        if title.is_empty() || title.len()>MAX_PAGE_TITLE || title.chars().any(char::is_control) {
            return Err(INVALID);
        }
        let register=self.register_page.ok_or(UNAVAILABLE)?;
        let status=unsafe {register(self.context,title.as_ptr(),title.len() as u32,Some(render),Some(close))};
        if status==0 {Ok(())} else {Err(status)}
    }

    pub fn read_data_directory(&self, offset: u32, rows: &mut [DirectoryEntry]) -> Result<usize, i32> {
        let capacity = directory_capacity(rows)?;
        let read = self.read_data_directory.ok_or(UNAVAILABLE)?;
        let count = unsafe { read(self.context, offset, rows.as_mut_ptr(), capacity) };
        directory_count(count, capacity)
    }

    pub fn page_directory_reader(&self) -> Result<PageDirectoryReader, i32> {
        let read = self.read_page_directory.ok_or(UNAVAILABLE)?;
        Ok(PageDirectoryReader {
            read,
            read_at: self.read_page_directory_at,
            _owner: PhantomData,
        })
    }
}

fn directory_capacity(rows: &[DirectoryEntry]) -> Result<u32, i32> {
    if rows.is_empty() || rows.len() > DIRECTORY_PAGE_SIZE {
        return Err(INVALID);
    }
    Ok(rows.len() as u32)
}

fn directory_count(count: i32, capacity: u32) -> Result<usize, i32> {
    if count < 0 {
        return Err(count);
    }
    if count as u32 > capacity {
        return Err(INVALID);
    }
    Ok(count as usize)
}

#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(mem::size_of::<Header>() == 8);
    assert!(mem::size_of::<ApiTable>() == 16);
    assert!(mem::size_of::<DirectoryApiTable>() == 20);
    assert!(mem::size_of::<UiApiTable>() == 24);
    assert!(mem::size_of::<PageDirectoryApiTable>() == 28);
    assert!(mem::size_of::<PageDirectoryPathApiTable>() == 32);
    assert!(mem::size_of::<DirectoryEntry>() == 98);
    assert!(mem::size_of::<ModuleDescriptor>() == 48);
};
