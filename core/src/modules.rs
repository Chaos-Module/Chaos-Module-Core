//! UI-owner registry for resident, verified modules. The loader owns residency;
//! switching a function off drops its active state and UI text.

use chaos_sdk::{
    ApiTable, Header, IdentityField, ModuleDescriptor, ABI_MISMATCH, INVALID, MAX_TEXT, NO_SPACE,
    RESTART_REQUIRED, UNAVAILABLE,
};
use core::{ffi::c_void, slice, str};

pub type ReadIdentity = fn(IdentityField, &mut [u8]) -> Result<usize, i32>;

const ALREADY_REGISTERED: i32 = -17;

pub struct Registry<const N: usize> {
    slots: [Option<Module>; N],
    read_identity: ReadIdentity,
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
}

struct Activation<'a> {
    read_identity: ReadIdentity,
    output: &'a mut ModuleText,
}

static API: ApiTable = ApiTable {
    header: Header::for_type::<ApiTable>(),
    read_identity: Some(read_identity),
    publish_text: Some(publish_text),
};

impl<const N: usize> Registry<N> {
    pub const fn new(read_identity: ReadIdentity) -> Self {
        Self {
            slots: [const { None }; N],
            read_identity,
        }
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
        };
        let mut context = Activation {
            read_identity,
            output: &mut output,
        };
        let status = unsafe { activate(&API, (&mut context as *mut Activation<'_>).cast()) };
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
