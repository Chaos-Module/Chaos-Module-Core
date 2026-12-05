//! Opt-in delivery manager for the two build-approved modules.

use crate::{
    generated_symbols::FS_O_NOFOLLOW,
    io,
    modules::Registry,
    platform::{
        self, directory,
        native_modules::{self, LoadError},
    },
};
use chaos_sdk::{
    IdentityField, ModuleDescriptor, MAX_ID, MAX_TEXT, NO_SPACE, RESTART_REQUIRED, UNAVAILABLE,
};
use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, Ordering},
};
use sha2::{Digest, Sha256};

struct Approved {
    id: &'static str,
    version: &'static [u8],
    path: &'static [u8],
    inbox: &'static [u8],
    stage: &'static [u8],
    name: &'static [u8],
    length: usize,
    digest: [u8; 32],
}

include!(env!("CHAOS_P2_SPECS"));

const REQUEST: &[u8] = b"/data/chaos/p2.request\0";
const RESULT: &[u8] = b"/data/chaos/p2.result\0";
const RESULT_STAGE: &[u8] = b"/data/chaos/p2.result.stage\0";
const CATALOG: &[u8] = b"/data/chaos/p2.catalog\0";
const CATALOG_STAGE: &[u8] = b"/data/chaos/p2.catalog.stage\0";
const TOKEN_LEN: usize = 16;
const COUNT: usize = APPROVED.len();
const POLL_US: u32 = 1_000_000;
const UI_POLL_MS: u32 = 150;
const CREATE_STAGE: i32 =
    platform::O_WRONLY | platform::O_CREAT | platform::O_TRUNC | FS_O_NOFOLLOW;

static STARTED: AtomicBool = AtomicBool::new(false);
static UI_REQUEST: AtomicPtr<UiRequest> = AtomicPtr::new(ptr::null_mut());
static UI_DONE: AtomicBool = AtomicBool::new(false);
static mut REGISTRY: Registry<COUNT> =
    Registry::with_directory(read_identity, directory::read_data_directory)
        .with_page_directory(directory::read_page_directory)
        .with_page_directory_at(directory::read_page_directory_at);

#[derive(Clone, Copy)]
enum Action {
    Enable,
    Disable,
    Status,
}

#[derive(Clone, Copy)]
enum Residency {
    Unloaded,
    Registered,
    RestartRequired,
}

#[derive(Clone, Copy)]
struct Slot {
    residency: Residency,
    active: bool,
}

struct Preview {
    bytes: [u8; MAX_TEXT],
    len: usize,
}

impl Preview {
    const EMPTY: Self = Self {
        bytes: [0; MAX_TEXT],
        len: 0,
    };
}

struct UiRequest {
    id: &'static str,
    action: Action,
    descriptor: *const ModuleDescriptor,
    result: Result<(), i32>,
    preview: Preview,
}

pub(crate) unsafe fn start() {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let timer = platform::lv_timer_create(dispatch_ui, UI_POLL_MS, ptr::null_mut());
    if timer.is_null() {
        return;
    }
    if native_modules::spawn(b"chaos.p2\0", worker) <= 0 {
        platform::lv_timer_del(timer);
    }
}

extern "C" fn worker(_argc: i32, _argv: *mut *mut u8) -> i32 {
    let mut slots = [Slot {
        residency: Residency::Unloaded,
        active: false,
    }; COUNT];
    let mut advertised = false;
    loop {
        if !advertised {
            advertised = publish_file(CATALOG_STAGE, CATALOG, CATALOG_CONTENT);
        }
        let mut input = [0; TOKEN_LEN + 1 + 7 + 1 + MAX_ID + 2];
        let count =
            unsafe { io::chaos_fs_read(REQUEST.as_ptr(), input.as_mut_ptr(), input.len() as u32) };
        if count > 0 && native_modules::unlink_if_present(REQUEST) {
            if let Some((token, action, index)) = parse_request(&input[..count as usize]) {
                let Some(index) = index else {
                    write_statuses(token, &slots);
                    native_modules::delay(POLL_US);
                    continue;
                };
                let module = &APPROVED[index];
                let mut preview = Preview::EMPTY;
                let status = match action {
                    Action::Enable => enable_module(module, &mut slots[index], &mut preview),
                    Action::Disable => disable_module(module, &mut slots[index]),
                    Action::Status => module_status(module, &slots[index], Some(&mut preview)),
                };
                write_result(token, module.id, status, &preview);
            }
        }
        native_modules::delay(POLL_US);
    }
}

fn parse_request(request: &[u8]) -> Option<(&[u8; TOKEN_LEN], Action, Option<usize>)> {
    let mut fields = request.strip_suffix(b"\n")?.split(|&byte| byte == b' ');
    let token: &[u8; TOKEN_LEN] = fields.next()?.try_into().ok()?;
    if !token
        .iter()
        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))
    {
        return None;
    }
    let action = match fields.next()? {
        b"enable" => Action::Enable,
        b"disable" => Action::Disable,
        b"status" => Action::Status,
        _ => return None,
    };
    let id = fields.next()?;
    if fields.next().is_some() {
        return None;
    }
    if matches!(action, Action::Status) && id == b"*" {
        return Some((token, action, None));
    }
    let index = APPROVED
        .iter()
        .position(|module| module.id.as_bytes() == id)?;
    Some((token, action, Some(index)))
}

fn enable_module(module: &Approved, slot: &mut Slot, preview: &mut Preview) -> &'static str {
    if matches!(slot.residency, Residency::RestartRequired) {
        return "restart_required";
    }
    if slot.active {
        return if native_modules::unlink_if_present(module.inbox) {
            "already_active"
        } else {
            "active_cleanup_pending"
        };
    }

    if let Err(status) = stage_upload(module) {
        return status;
    }
    if !native_modules::rename_path(module.stage, module.path) {
        return cleanup_status(module.stage, "deployment_failed");
    }

    let mut descriptor = ptr::null();
    if matches!(slot.residency, Residency::Unloaded) {
        match unsafe { native_modules::load(module.path, module.name) } {
            Ok(loaded) => descriptor = loaded,
            Err(LoadError::Failed) => return cleanup_status(module.path, "load_failed"),
            Err(LoadError::BadDescriptor) => {
                slot.residency = Residency::RestartRequired;
                return "restart_required";
            }
        }
    }

    let request = run_on_ui(module.id, Action::Enable, descriptor);
    if request.result == Err(RESTART_REQUIRED) {
        slot.residency = Residency::RestartRequired;
        return "restart_required";
    }

    slot.residency = Residency::Registered;
    if request.result.is_err() {
        return cleanup_status(module.path, "activation_failed");
    }
    slot.active = true;
    *preview = request.preview;
    "active"
}

fn disable_module(module: &Approved, slot: &mut Slot) -> &'static str {
    if matches!(slot.residency, Residency::RestartRequired) {
        return "restart_required";
    }
    if slot.active {
        let request = run_on_ui(module.id, Action::Disable, ptr::null());
        if request.result.is_err() {
            return "stop_failed";
        }
        slot.active = false;
    }
    let removed = native_modules::unlink_if_present(module.path)
        & native_modules::unlink_if_present(module.stage)
        & native_modules::unlink_if_present(module.inbox);
    if removed {
        "disabled"
    } else {
        "cleanup_pending"
    }
}

fn module_status(module: &Approved, slot: &Slot, preview: Option<&mut Preview>) -> &'static str {
    if matches!(slot.residency, Residency::RestartRequired) {
        return "restart_required";
    }
    if slot.active {
        if let Some(preview) = preview {
            *preview = run_on_ui(module.id, Action::Status, ptr::null()).preview;
        }
        return "active";
    }
    for path in [module.path, module.stage, module.inbox] {
        let fd = unsafe { platform::fs_open(path.as_ptr(), platform::O_RDONLY | FS_O_NOFOLLOW, 0) };
        if fd == -2 {
            continue;
        }
        return if fd >= 0 && unsafe { platform::fs_close(fd) } == 0 {
            "inactive_with_files"
        } else {
            "status_unavailable"
        };
    }
    "disabled"
}

fn stage_upload(module: &Approved) -> Result<(), &'static str> {
    if !native_modules::unlink_if_present(module.stage) {
        return Err("cleanup_pending");
    }
    let input =
        unsafe { platform::fs_open(module.inbox.as_ptr(), platform::O_RDONLY | FS_O_NOFOLLOW, 0) };
    if input == -2 {
        return Err("delivery_required");
    }
    if input < 0 {
        return Err("delivery_failed");
    }
    let output = unsafe { platform::fs_open(module.stage.as_ptr(), CREATE_STAGE, 0o600) };
    let copied = if output < 0 {
        Err("delivery_failed")
    } else {
        copy_upload(module.length, input, output)
    };
    let input_closed = unsafe { platform::fs_close(input) } == 0;
    let output_closed = output < 0 || unsafe { platform::fs_close(output) } == 0;
    let consumed = native_modules::unlink_if_present(module.inbox);
    let result = if !consumed {
        Err("cleanup_pending")
    } else if !input_closed || !output_closed {
        Err("delivery_failed")
    } else {
        copied.and_then(|()| verify_stage(module))
    };
    result.map_err(|status| cleanup_status(module.stage, status))
}

fn cleanup_status(path: &[u8], status: &'static str) -> &'static str {
    if native_modules::unlink_if_present(path) {
        status
    } else {
        "cleanup_pending"
    }
}

fn copy_upload(expected: usize, input: i32, output: i32) -> Result<(), &'static str> {
    let mut buffer = [0u8; 512];
    let mut total = 0;
    loop {
        let count =
            unsafe { platform::fs_read(input, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
        if count == 0 {
            return if total == expected {
                Ok(())
            } else {
                Err("unverified")
            };
        }
        if count < 0 || count as usize > buffer.len() {
            return Err("delivery_failed");
        }
        let count = count as usize;
        if count > expected - total {
            return Err("unverified");
        }
        let bytes = &buffer[..count];
        if !unsafe { io::fs_write_all(output, bytes) } {
            return Err("delivery_failed");
        }
        total += count;
    }
}

fn verify_stage(module: &Approved) -> Result<(), &'static str> {
    let fd =
        unsafe { platform::fs_open(module.stage.as_ptr(), platform::O_RDONLY | FS_O_NOFOLLOW, 0) };
    if fd < 0 {
        return Err("delivery_failed");
    }
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 512];
    let mut total = 0;
    let result = loop {
        let count =
            unsafe { platform::fs_read(fd, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
        if count == 0 {
            break if total == module.length && hash.finalize()[..] == module.digest {
                Ok(())
            } else {
                Err("unverified")
            };
        }
        if count < 0 || count as usize > buffer.len() {
            break Err("delivery_failed");
        }
        let count = count as usize;
        if count > module.length - total {
            break Err("unverified");
        }
        total += count;
        hash.update(&buffer[..count]);
    };
    if unsafe { platform::fs_close(fd) } != 0 {
        return Err("delivery_failed");
    }
    result
}

fn run_on_ui(id: &'static str, action: Action, descriptor: *const ModuleDescriptor) -> UiRequest {
    let mut request = UiRequest {
        id,
        action,
        descriptor,
        result: Err(UNAVAILABLE),
        preview: Preview::EMPTY,
    };
    // Only the worker owns the request storage. It lends exclusive access to
    // the UI callback and waits for that borrow to end before accessing it.
    UI_DONE.store(false, Ordering::Relaxed);
    UI_REQUEST.store(ptr::addr_of_mut!(request), Ordering::Release);
    while !UI_DONE.load(Ordering::Acquire) {
        native_modules::delay(50_000);
    }
    request
}

unsafe extern "C" fn dispatch_ui(_timer: *mut c_void) {
    let request = UI_REQUEST.swap(ptr::null_mut(), Ordering::AcqRel);
    if request.is_null() {
        return;
    }
    let request = &mut *request;
    let registry = &mut *ptr::addr_of_mut!(REGISTRY);
    let page_index = APPROVED.iter().position(|module| module.id==request.id);
    if matches!(request.action,Action::Disable) {
        if let Some(index)=page_index {crate::plugin_pages::close(index);}
    }
    request.result = if !request.descriptor.is_null()
        && registry.register(request.id, &*request.descriptor).is_err()
    {
        Err(RESTART_REQUIRED)
    } else {
        match request.action {
            Action::Enable => registry.set_enabled(request.id, true).map(|_| ()),
            Action::Disable => registry.set_enabled(request.id, false).map(|_| ()),
            Action::Status => Ok(()),
        }
    };
    if !matches!(request.action,Action::Status) {
        if let Some(index)=page_index {
            crate::plugin_pages::set(index,registry.active_page(request.id),APPROVED[index].version);
        }
    }
    if request.result.is_ok() && !matches!(request.action, Action::Disable) {
        if let Some(text) = registry.active_text(request.id) {
            request.preview.bytes[..text.len()].copy_from_slice(text.as_bytes());
            request.preview.len = text.len();
        }
    }
    UI_DONE.store(true, Ordering::Release);
}

fn write_result(token: &[u8; TOKEN_LEN], id: &str, status: &str, preview: &Preview) {
    let mut record = [0; TOKEN_LEN + MAX_ID + MAX_TEXT + 48];
    let mut end = 0;
    for bytes in [
        token.as_slice(),
        b" ",
        id.as_bytes(),
        b" ",
        status.as_bytes(),
        b"\n",
        &preview.bytes[..preview.len],
    ] {
        record[end..end + bytes.len()].copy_from_slice(bytes);
        end += bytes.len();
    }
    publish_result(&record[..end]);
}

fn write_statuses(token: &[u8; TOKEN_LEN], slots: &[Slot]) {
    const HEADER: &[u8] = b" * statuses\n";
    let mut record = [0; TOKEN_LEN + HEADER.len() + COUNT * (MAX_ID + 32)];
    record[..TOKEN_LEN].copy_from_slice(token);
    record[TOKEN_LEN..TOKEN_LEN + HEADER.len()].copy_from_slice(HEADER);
    let mut end = TOKEN_LEN + HEADER.len();
    for (module, slot) in APPROVED.iter().zip(slots) {
        let status = module_status(module, slot, None);
        for bytes in [module.id.as_bytes(), b" ", status.as_bytes(), b"\n"] {
            record[end..end + bytes.len()].copy_from_slice(bytes);
            end += bytes.len();
        }
    }
    publish_result(&record[..end]);
}

fn publish_result(contents: &[u8]) {
    while !publish_file(RESULT_STAGE, RESULT, contents) {
        native_modules::delay(POLL_US);
    }
}

fn publish_file(stage: &[u8], destination: &[u8], contents: &[u8]) -> bool {
    if !native_modules::unlink_if_present(stage) {
        return false;
    }
    let fd = unsafe { platform::fs_open(stage.as_ptr(), CREATE_STAGE, 0o600) };
    if fd < 0 {
        return false;
    }
    let wrote = unsafe { io::fs_write_all(fd, contents) };
    let closed = unsafe { platform::fs_close(fd) } == 0;
    wrote && closed && native_modules::rename_path(stage, destination)
}

fn read_identity(field: IdentityField, out: &mut [u8]) -> Result<usize, i32> {
    let mut value = [0; 256];
    let found = match field {
        IdentityField::Model => platform::runtime_model(&mut value),
        IdentityField::Firmware => platform::runtime_property(b"ro.build.version\0", &mut value),
    };
    if !found {
        return Err(UNAVAILABLE);
    }
    let length = value
        .iter()
        .position(|&byte| byte == 0)
        .ok_or(UNAVAILABLE)?;
    let target = out.get_mut(..length).ok_or(NO_SPACE)?;
    target.copy_from_slice(&value[..length]);
    Ok(length)
}
