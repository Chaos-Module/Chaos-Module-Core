//! UI-owner registry for resident, verified modules. The loader owns residency;
//! switching a function off drops its active state and UI text.

use chaos_sdk::{
    ApiTable, DirectoryApiTable, DirectoryEntry, Header, IdentityField, ModuleDescriptor,
    ABI_MISMATCH, DIRECTORY_PAGE_SIZE, INVALID, MAX_TEXT, NO_SPACE, RESTART_REQUIRED, UNAVAILABLE,
    UiApiTable, PageDirectoryApiTable, PageRegistration, ReadPageDirectory, RenderPage, ClosePage, MAX_PAGE_TITLE,
    PageDirectoryPathApiTable, ReadPageDirectoryAt,
};
use core::{ffi::c_void, slice, str};

pub type ReadIdentity = fn(IdentityField, &mut [u8]) -> Result<usize, i32>;
pub type ReadDataDirectory = fn(u32, &mut [DirectoryEntry]) -> Result<usize, i32>;

const ALREADY_REGISTERED: i32 = -17;

pub struct Registry<const N: usize> {
    slots: [Option<Module>; N],
    read_identity: ReadIdentity,
    read_data_directory: Option<ReadDataDirectory>,
    read_page_directory: Option<ReadPageDirectory>,
    read_page_directory_at: Option<ReadPageDirectoryAt>,
}

struct Module {
    descriptor: &'static ModuleDescriptor,
    activity: Activity,
}

enum Activity {
    Inactive,
    Active(ModuleText),
    CleanupFailed,
}

struct ModuleText {
    bytes: [u8; MAX_TEXT],
    length: usize,
    page: Option<PageRegistration>,
}

struct Activation<'a> {
    read_identity: ReadIdentity,
    read_data_directory: Option<ReadDataDirectory>,
    output: &'a mut ModuleText,
}

const UI_API: UiApiTable = UiApiTable {
    directory: DirectoryApiTable { base: ApiTable {
        header: Header::for_type::<PageDirectoryPathApiTable>(),
        read_identity: Some(read_identity),
        publish_text: Some(publish_text),
    },
    read_data_directory: Some(read_data_directory) },
    register_page: Some(register_page),
};

impl<const N: usize> Registry<N> {
    pub const fn new(read_identity: ReadIdentity) -> Self {
        Self {
            slots: [const { None }; N],
            read_identity,
            read_data_directory: None,
            read_page_directory: None,
            read_page_directory_at: None,
        }
    }

    pub const fn with_directory(read_identity: ReadIdentity, read_directory: ReadDataDirectory) -> Self {
        Self {
            read_data_directory: Some(read_directory),
            ..Self::new(read_identity)
        }
    }

    pub const fn with_page_directory(mut self, read: ReadPageDirectory) -> Self {
        self.read_page_directory = Some(read);
        self
    }

    pub const fn with_page_directory_at(mut self, read: ReadPageDirectoryAt) -> Self {
        self.read_page_directory_at = Some(read);
        self
    }

    /// `expected_id` comes from the validated manifest, not from the module.
    ///
    /// # Safety
    /// The image must remain resident, and both callbacks must implement the SDK
    /// contract. The caller must authenticate the image before registering it.
    pub unsafe fn register(
        &mut self,
        expected_id: &str,
        descriptor: &'static ModuleDescriptor,
    ) -> Result<(), i32> {
        if !descriptor.header.accepts::<ModuleDescriptor>() {
            return Err(ABI_MISMATCH);
        }
        if descriptor.validated_id() != Some(expected_id)
            || descriptor.activate.is_none()
            || descriptor.deactivate.is_none()
        {
            return Err(INVALID);
        }
        if self.find(expected_id).is_some() {
            return Err(ALREADY_REGISTERED);
        }
        let slot = self
            .slots
            .iter_mut()
            .find(|slot| slot.is_none())
            .ok_or(NO_SPACE)?;
        *slot = Some(Module {
            descriptor,
            activity: Activity::Inactive,
        });
        Ok(())
    }

    /// Call only on the UI owner. Enable publishes output atomically on success.
    /// On failure we call teardown to roll back any partially acquired resources.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<bool, i32> {
        let read_identity = self.read_identity;
        let read_data_directory = self.read_data_directory;
        let read_page_directory = self.read_page_directory;
        let read_page_directory_at = self.read_page_directory_at;
        let module = self.find_mut(id).ok_or(UNAVAILABLE)?;
        if matches!(module.activity, Activity::CleanupFailed) {
            return Err(RESTART_REQUIRED);
        }
        if matches!(module.activity, Activity::Active(_)) == enabled {
            return Ok(false);
        }
        let deactivate = module.descriptor.deactivate.ok_or(INVALID)?;
        if !enabled {
            let status = unsafe { deactivate() };
            if status != 0 {
                return Err(status);
            }
            module.activity = Activity::Inactive;
            return Ok(true);
        }

        let activate = module.descriptor.activate.ok_or(INVALID)?;
        let mut output = ModuleText {
            bytes: [0; MAX_TEXT],
            length: 0,
            page: None,
        };
        let mut context = Activation {
            read_identity,
            read_data_directory,
            output: &mut output,
        };
        let page_api = PageDirectoryPathApiTable {
            directory: PageDirectoryApiTable {
                ui: UI_API,
                read_page_directory,
            },
            read_page_directory_at,
        };
        let api = core::ptr::addr_of!(page_api).cast::<ApiTable>();
        let status = unsafe { activate(api, (&mut context as *mut Activation<'_>).cast()) };
        if status != 0 {
            if unsafe { deactivate() } != 0 {
                module.activity = Activity::CleanupFailed;
                return Err(RESTART_REQUIRED);
            }
            return Err(status);
        }
        module.activity = Activity::Active(output);
        Ok(true)
    }

    /// Package files may be removed only after a successful stop. Registration
    /// remains available for the same resident image when the phone redelivers it.
    pub fn can_release_package(&self, id: &str) -> bool {
        self.find(id)
            .is_some_and(|module| matches!(module.activity, Activity::Inactive))
    }

    /// Returns text only while the module is active. Page code can use `None`
    /// to omit the function from a list even when its image remains resident.
    pub fn active_text(&self, id: &str) -> Option<&str> {
        let Activity::Active(active) = &self.find(id)?.activity else {
            return None;
        };
        str::from_utf8(&active.bytes[..active.length]).ok()
    }

    pub fn active_page(&self, id: &str) -> Option<PageRegistration> {
        let Activity::Active(active)=&self.find(id)?.activity else { return None; };
        active.page
    }

    fn find(&self, id: &str) -> Option<&Module> {
        self.slots
            .iter()
            .flatten()
            .find(|module| module.descriptor.validated_id() == Some(id))
    }

    fn find_mut(&mut self, id: &str) -> Option<&mut Module> {
        self.slots
            .iter_mut()
            .flatten()
            .find(|module| module.descriptor.validated_id() == Some(id))
    }
}

unsafe extern "C" fn read_identity(
    context: *mut c_void,
    field: u32,
    out: *mut u8,
    len: u32,
) -> i32 {
    if context.is_null() || out.is_null() || len == 0 || len as usize > MAX_TEXT {
        return INVALID;
    }
    let field = match field {
        field if field == IdentityField::Model as u32 => IdentityField::Model,
        field if field == IdentityField::Firmware as u32 => IdentityField::Firmware,
        _ => return INVALID,
    };
    let context = unsafe { &*context.cast::<Activation<'_>>() };
    let output = unsafe { slice::from_raw_parts_mut(out, len as usize) };
    match (context.read_identity)(field, output) {
        Ok(length) if length <= output.len() => length as i32,
        Ok(_) => INVALID,
        Err(status) if status < 0 => status,
        Err(_) => INVALID,
    }
}

unsafe extern "C" fn publish_text(context: *mut c_void, text: *const u8, len: u32) -> i32 {
    if context.is_null() || text.is_null() || len == 0 || len as usize > MAX_TEXT {
        return INVALID;
    }
    let source = unsafe { slice::from_raw_parts(text, len as usize) };
    if source.contains(&0) || str::from_utf8(source).is_err() {
        return INVALID;
    }
    let context = unsafe { &mut *context.cast::<Activation<'_>>() };
    context.output.bytes[..source.len()].copy_from_slice(source);
    context.output.length = source.len();
    0
}

unsafe extern "C" fn read_data_directory(
    context: *mut c_void,
    offset: u32,
    rows: *mut DirectoryEntry,
    capacity: u32,
) -> i32 {
    if context.is_null() || rows.is_null() || capacity == 0 || capacity as usize > DIRECTORY_PAGE_SIZE {
        return INVALID;
    }
    let context = unsafe { &*context.cast::<Activation<'_>>() };
    let Some(read_directory) = context.read_data_directory else {
        return UNAVAILABLE;
    };
    let rows = unsafe { slice::from_raw_parts_mut(rows, capacity as usize) };
    match read_directory(offset, rows) {
        Ok(count) if count <= rows.len() => count as i32,
        Err(status) if status < 0 => status,
        _ => INVALID,
    }
}

unsafe extern "C" fn register_page(context:*mut c_void,title:*const u8,length:u32,
    render:Option<RenderPage>,close:Option<ClosePage>) -> i32 {
    if context.is_null() || title.is_null() || length==0 || length as usize>MAX_PAGE_TITLE { return INVALID; }
    let (Some(render),Some(close))=(render,close) else {return INVALID;};
    let text=unsafe {slice::from_raw_parts(title,length as usize)};
    let Ok(text)=str::from_utf8(text) else {return INVALID;};
    if text.chars().any(char::is_control) {return INVALID;}
    let context=unsafe {&mut *context.cast::<Activation<'_>>()};
    if context.output.page.is_some() {return ALREADY_REGISTERED;}
    let mut page=PageRegistration {title:[0;MAX_PAGE_TITLE+1],render,close};
    page.title[..text.len()].copy_from_slice(text.as_bytes());
    context.output.page=Some(page);
    0
}
