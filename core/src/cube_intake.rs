//! Stage reviewed Cube packages and their native images in the Core worker.
//! The allowlist binds the complete archive to the target profile.

#[path = "cube_resources.rs"]
mod resources;

use crate::{
    cube_abi::{Registration, Resident},
    cube_runtime::{self, Action, Outcome},
    generated_symbols::FS_O_NOFOLLOW,
    io, platform,
};
#[cfg(not(chaos_lvgl8))]
use platform::cube_registration::{load_verified, register_device};
use platform::directory::ensure_directory;
use platform::native_modules::{delay, missing_file, rename_path, spawn, unlink_if_present};
use resources::ResourcePlan;
use sha2::{Digest, Sha256};
use core::{ptr, sync::atomic::{AtomicU8, Ordering}};

const POLL_US: u32 = 1_000_000;
const READ: i32 = platform::O_RDONLY | FS_O_NOFOLLOW;
const WRITE: i32 = platform::O_WRONLY | platform::O_CREAT | platform::O_TRUNC | FS_O_NOFOLLOW;
const CATALOG_PATH: &[u8] = b"/data/chaos/cube.catalog\0";
const CATALOG_STAGE: &[u8] = b"/data/chaos/cube.catalog.stage\0";
const STATUS_PATH: &[u8] = b"/data/chaos/cube.status\0";
const STATUS_STAGE: &[u8] = b"/data/chaos/cube.status.stage\0";
const STATUS_REQUEST: &[u8] = b"/data/chaos/cube.status.request\0";
const STATUS_REPLY: &[u8] = b"/data/chaos/cube.status.reply\0";
const STATUS_REPLY_STAGE: &[u8] = b"/data/chaos/cube.status.reply.stage\0";

struct ApprovedPackage {
    inbox: &'static [u8],
    claimed: &'static [u8],
    stage: &'static [u8],
    published: &'static [u8],
    module_stage: &'static [u8],
    module_path: &'static [u8],
    status: &'static [u8],
    status_stage: &'static [u8],
    load_request: &'static [u8],
    disable_request: &'static [u8],
    load_result: &'static [u8],
    load_result_stage: &'static [u8],
    data_directory: &'static [u8],
    settings_directory: &'static [u8],
    enabled_path: &'static [u8],
    enabled_stage: &'static [u8],
    name: &'static [u8],
    version: &'static [u8],
    bundled: Option<&'static [u8]>,
    id: &'static [u8],
    #[cfg(not(chaos_lvgl8))]
    load_name: &'static [u8],
    archive: Artifact,
    module: Artifact,
    module_offset: usize,
    resources: ResourcePlan,
}

struct Artifact {
    size: usize,
    digest: [u8; 32],
}

struct CopySpan {
    fd: i32,
    start: usize,
    end: usize,
}

include!(env!("CHAOS_CUBE_APPROVALS"));
pub(crate) const COUNT: usize = APPROVED_PACKAGES.len();

// UI only exchanges bounded commands/snapshots. All file IO and loading stay
// on the worker; one outstanding UI command per module prevents lost clicks.
static COMMANDS: [AtomicU8; COUNT] = [const { AtomicU8::new(0) }; COUNT];
static STATES: [AtomicU8; COUNT] = [const { AtomicU8::new(0) }; COUNT];
static RESULTS: [AtomicU8; COUNT] = [const { AtomicU8::new(0) }; COUNT];

pub(crate) fn metadata(index: usize) -> Option<(&'static [u8], &'static [u8])> {
    APPROVED_PACKAGES.get(index).map(|p| (p.name, p.version))
}

pub(crate) fn snapshot(index: usize) -> (u8, u8, u8) {
    (STATES[index].load(Ordering::Acquire), RESULTS[index].load(Ordering::Acquire),
     COMMANDS[index].load(Ordering::Acquire))
}

pub(crate) fn set_enabled(index: usize, enabled: bool) -> bool {
    index < COUNT && COMMANDS[index].compare_exchange(0, if enabled {1} else {2},
        Ordering::AcqRel, Ordering::Acquire).is_ok()
}

pub(crate) fn status_text(index: usize) -> &'static [u8] {
    let (state, result, command) = snapshot(index);
    if command != 0 || state == ModuleState::Working as u8 { return "处理中\0".as_bytes(); }
    match result {
        1 => "文件读写失败，请重试\0".as_bytes(),
        2 => "缺少安装包，请重新安装\0".as_bytes(),
        3 => "安装包校验失败\0".as_bytes(),
        4 => "启用失败，请重试\0".as_bytes(),
        5 => "停用失败，仍在运行\0".as_bytes(),
        6 => "需要重启 Core\0".as_bytes(),
        _ => match state {
            x if x == ModuleState::Active as u8 => "已启用\0".as_bytes(),
            x if x == ModuleState::CleanupPending as u8 => "正在清理\0".as_bytes(),
            x if x == ModuleState::RestartRequired as u8 => "需要重启 Core\0".as_bytes(),
            _ => "未启用\0".as_bytes(),
        },
    }
}

pub(crate) fn connect_module(index: usize) -> Option<crate::connect::Module> {
    let package = APPROVED_PACKAGES.get(index)?;
    Some(crate::connect::Module {
        id: &package.id[..package.id.len() - 1],
        length: package.archive.size as u32,
    })
}

pub(crate) fn connect_mailbox(mailbox: crate::connect::Mailbox) -> Option<&'static [u8]> {
    use crate::connect::Mailbox::*;
    match mailbox {
        Catalog => Some(CATALOG_PATH),
        StatusRequest => Some(STATUS_REQUEST),
        StatusReply => Some(STATUS_REPLY),
        Incoming(index) => Some(APPROVED_PACKAGES.get(index)?.inbox),
        Load(index) => Some(APPROVED_PACKAGES.get(index)?.load_request),
        Stop(index) => Some(APPROVED_PACKAGES.get(index)?.disable_request),
        Result(index) => Some(APPROVED_PACKAGES.get(index)?.load_result),
    }
}

#[derive(Clone, Copy)]
struct WorkerSlot {
    registration: Registration,
    pending: Pending,
    prepared_resources: bool,
    protects_resources: bool,
    deployed: bool,
    restart_required: bool,
    request: Request,
}

#[derive(Clone, Copy)]
enum Pending {
    Idle,
    Enable,
    Disable,
    Cleanup,
    FinishLoad { status: Option<&'static [u8]>, keep: bool },
    FinishStop(&'static [u8]),
}

#[derive(Clone, Copy)]
enum IntakeError {
    Io,
    Missing,
    Rejected,
}

#[derive(Clone, Copy)]
enum Request {
    Local,
    Phone([u8; 16]),
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum ModuleState {
    Disabled,
    Installed,
    Working,
    Active,
    CleanupPending,
    RestartRequired,
}

impl WorkerSlot {
    fn state(&self) -> ModuleState {
        match self.pending {
            Pending::Cleanup => ModuleState::CleanupPending,
            Pending::Idle if self.restart_required => ModuleState::RestartRequired,
            Pending::Idle if self.protects_resources => ModuleState::Active,
            Pending::Idle if self.deployed => ModuleState::Installed,
            Pending::Idle => ModuleState::Disabled,
            _ => ModuleState::Working,
        }
    }
}

pub fn start() {
    // This callback runs once on the UI owner. File IO stays on the worker.
    unsafe {
        let timer = cube_runtime::start();
        if !timer.is_null() && spawn(b"chaos.cube\0", worker) <= 0 {
            platform::lv_timer_del(timer);
        }
    }
}

extern "C" fn worker(_: i32, _: *mut *mut u8) -> i32 {
    #[cfg(not(chaos_lvgl8))]
    let driver_ready = register_device();
    #[cfg(chaos_lvgl8)]
    let driver_ready = true; // The staged backend reads the descriptor from its own allocation.
    let mut slots = [WorkerSlot {
        registration: Registration::NotLoaded,
        pending: Pending::Idle,
        prepared_resources: false,
        protects_resources: false,
        deployed: false,
        restart_required: false,
        request: Request::Local,
    }; COUNT];
    unlink_if_present(CATALOG_PATH);
    unlink_if_present(STATUS_PATH);
    unlink_if_present(STATUS_REPLY);
    for (index, (package, slot)) in APPROVED_PACKAGES.iter().zip(&mut slots).enumerate() {
        unlink_if_present(package.load_result);
        slot.deployed = deployment_valid(package);
        // Unknown/corrupt preferences fail closed. Missing preferences default
        // to enabled only for packages actually shipped by this installer.
        match desired_enabled(package) {
            Ok(true) if matches!(read_request(package.disable_request), Ok(None))
                && matches!(read_request(package.load_request), Ok(None)) => {
                if let Err(status) = prepare_enable(package, slot) {
                    publish_result(package, Request::Local, status);
                }
            }
            Err(_) => { publish_result(package, Request::Local, b"io_error\n"); }
            _ => {}
        }
        STATES[index].store(slot.state() as u8, Ordering::Release);
    }
    let mut catalog_published = false;
    let mut published = None;
    loop {
        for (index, (package, slot)) in APPROVED_PACKAGES.iter().zip(&mut slots).enumerate() {
            process_command(index, package, slot);
            process_package(index, package, slot, driver_ready);
            STATES[index].store(slot.state() as u8, Ordering::Release);
        }
        let states = core::array::from_fn(|index| slots[index].state());
        if published != Some(states) && publish_snapshot(STATUS_STAGE, STATUS_PATH, &states, None) {
            published = Some(states);
        }
        if !catalog_published && published.is_some() && driver_ready {
            catalog_published = publish_status(CATALOG_STAGE, CATALOG_PATH, CATALOG);
        }
        if catalog_published {
            if let Ok(Some(Request::Phone(token))) = read_request(STATUS_REQUEST) {
                if publish_snapshot(STATUS_REPLY_STAGE, STATUS_REPLY, &states, Some(token)) {
                    unlink_if_present(STATUS_REQUEST);
                }
            }
        }
        // Module switches apply on the UI owner; their preference file is
        // written here so no UI callback ever opens a file.
        #[cfg(not(chaos_lvgl8))]
        crate::touch_palm::flush();
        delay(POLL_US);
    }
}

fn desired_enabled(package: &ApprovedPackage) -> Result<bool, IntakeError> {
    let fd = open(package.enabled_path, READ);
    if fd < 0 {
        return if missing_file(fd) { Ok(package.bundled.is_some()) } else { Err(IntakeError::Io) };
    }
    let mut byte = 0u8;
    let count = unsafe { platform::fs_read(fd, ptr::addr_of_mut!(byte).cast(), 1) };
    let enabled = byte == b'1';
    let result = if count == 1 && matches!(byte, b'0' | b'1')
        && unsafe { platform::fs_read(fd, ptr::addr_of_mut!(byte).cast(), 1) } == 0 {
        Ok(enabled)
    } else { Err(IntakeError::Io) };
    close(fd).and(result)
}

fn save_enabled(package: &ApprovedPackage, enabled: bool) -> bool {
    if request_state(package.enabled_path) == Some(true) && desired_enabled(package).ok() == Some(enabled) { return true; }
    publish_status(package.enabled_stage, package.enabled_path, if enabled { b"1" } else { b"0" })
}

fn deployment_valid(package: &ApprovedPackage) -> bool {
    // Presence is not approval: an image left behind by an earlier Core build
    // keeps its path but no longer matches the approved size/digest.
    verify_file(package.published, &package.archive, None).is_ok()
        && verify_file(package.module_path, &package.module, None).is_ok()
}

fn prepare_enable(package: &ApprovedPackage, slot: &mut WorkerSlot) -> Result<(), &'static [u8]> {
    // Never replace a valid deployment with a bundle silently, and never keep a
    // stale one. A device that upgraded Core still holds the previous archive
    // under the same published path; that copy cannot pass verification and
    // nothing else would replace it, so enabling would fail forever. Re-stage
    // the bundled copy (the exact package this Core was approved with) through
    // the same archive/image checks as intake before trusting the deployment.
    if !deployment_valid(package) {
        if let Some(path) = package.bundled {
            let fd = open(path, READ);
            if fd >= 0 {
                stage_package(package, fd).map_err(|error| match error {
                    IntakeError::Rejected => b"unverified\n".as_slice(),
                    _ => b"io_error\n".as_slice(),
                })?;
                slot.deployed = true;
            } else if !missing_file(fd) {
                return Err(b"io_error\n");
            }
            // A missing bundled asset is not an IO fault: fall through so the
            // deployment check reports the actual delivery/verification state.
        }
    }
    if publish_status(package.enabled_stage, package.load_request, b"1") { Ok(()) }
    else { Err(b"io_error\n") }
}

fn process_command(index: usize, package: &ApprovedPackage, slot: &mut WorkerSlot) {
    let command = COMMANDS[index].load(Ordering::Acquire);
    if command == 0 || !matches!(slot.pending, Pending::Idle)
        || !matches!(read_request(package.load_request), Ok(None))
        || !matches!(read_request(package.disable_request), Ok(None)) { return; }
    let enabled = command == 1;
    let result = if enabled { prepare_enable(package, slot) }
        else if publish_status(package.enabled_stage, package.disable_request, b"1") { Ok(()) }
        else { Err(b"io_error\n".as_slice()) };
    if let Err(status) = result { publish_result(package, Request::Local, status); }
    COMMANDS[index].store(0, Ordering::Release);
}

fn publish_snapshot(stage: &[u8], path: &[u8], states: &[ModuleState; COUNT], token: Option<[u8; 16]>) -> bool {
    let Ok(fd) = create_stage(stage) else { return false; };
    let write = |body: &[u8]| unsafe { io::fs_write_all(fd, body) };
    let wrote = write(b"chaos-cube-status 1")
        && token.is_none_or(|value| write(b" ") && write(&value)) && write(b"\n")
        && APPROVED_PACKAGES.iter().zip(states).all(|(package, state)| {
            let state = match state {
                ModuleState::Disabled => b" disabled\n".as_slice(),
                ModuleState::Installed => b" inactive_with_files\n",
                ModuleState::Working => b" working\n",
                ModuleState::Active => b" active\n",
                ModuleState::CleanupPending => b" cleanup_pending\n",
                ModuleState::RestartRequired => b" restart_required\n",
            };
            write(&package.id[..package.id.len() - 1]) && write(state)
        });
    close(fd).is_ok() && wrote && rename_path(stage, path)
}

fn process_package(
    index: usize,
    package: &ApprovedPackage,
    slot: &mut WorkerSlot,
    driver_ready: bool,
) {
    let stop = read_request(package.disable_request);
    let stop_requested = stop.as_ref().ok().copied().flatten();
    if let Some(request) = stop_requested {
        if !save_enabled(package, false) {
            publish_result(package, request, b"io_error\n");
            unlink_if_present(package.disable_request);
            return;
        }
    }
    let disabling = stop_requested.is_some();
    let path = match slot.pending {
        Pending::Idle => None,
        Pending::Enable => Some(package.load_request),
        Pending::Disable => Some(package.disable_request),
        Pending::Cleanup => {
            finish_cleanup(package, slot);
            return;
        }
        Pending::FinishLoad { status, keep } => {
            if let Some(request) = stop_requested {
                queue_ui(index, package, slot, Pending::Disable, Action::Disable, request);
            } else {
                finish_load(package, slot, status, keep);
            }
            return;
        }
        Pending::FinishStop(status) => {
            finish_stop(package, slot, status);
            return;
        }
    };
    if let Some(path) = path {
        if let Some(outcome) = cube_runtime::take_result(index) {
            let enabling = matches!(slot.pending, Pending::Enable);
            slot.restart_required = matches!(outcome, Outcome::RestartRequired);
            slot.pending = Pending::Idle;
            if matches!(outcome, Outcome::Disabled) {
                slot.prepared_resources = false;
                slot.protects_resources = false;
                finish_cleanup(package, slot);
            } else if enabling {
                let keep = matches!(outcome, Outcome::Active | Outcome::RestartRequired);
                slot.protects_resources |= keep;
                finish_load(package, slot, Some(outcome_status(outcome)), keep);
            } else {
                finish_stop(package, slot, outcome_status(outcome));
            }
            return;
        }
        let cancel = match slot.pending {
            Pending::Enable => disabling || request_state(path) == Some(false),
            Pending::Disable => matches!(stop, Ok(None)),
            _ => false,
        };
        if !cancel || !cube_runtime::cancel(index) {
            return;
        }
        if matches!(slot.pending, Pending::Enable) {
            finish_load(package, slot, (!disabling).then_some(b"cancelled\n".as_slice()), false);
            return;
        }
        slot.pending = Pending::Idle;
        publish_result(package, slot.request, b"cancelled\n");
    }
    if let Some(request) = stop_requested {
        queue_ui(index, package, slot, Pending::Disable, Action::Disable, request);
        return;
    }
    process_inbox(package, slot);
    process_load(package, index, slot, driver_ready);
}

fn claim(package: &ApprovedPackage) -> Option<Result<i32, IntakeError>> {
    let claimed = open(package.claimed, READ);
    if claimed >= 0 {
        return Some(Ok(claimed));
    }
    if !missing_file(claimed) {
        return Some(Err(IntakeError::Io));
    }
    // A sender publishes by renaming its completed upload to the inbox path.
    // A leftover claim from a reset takes priority over the next delivery.
    if !rename_path(package.inbox, package.claimed) {
        let inbox = open(package.inbox, READ);
        if inbox >= 0 {
            unsafe { platform::fs_close(inbox) };
            return Some(Err(IntakeError::Io));
        }
        return if missing_file(inbox) {
            None
        } else {
            Some(Err(IntakeError::Io))
        };
    }
    let fd = open(package.claimed, READ);
    Some(if fd < 0 { Err(IntakeError::Io) } else { Ok(fd) })
}

fn process_inbox(package: &ApprovedPackage, slot: &mut WorkerSlot) {
    let Some(claim) = claim(package) else {
        return;
    };
    let fd = match claim {
        Ok(fd) => fd,
        Err(_) => {
            publish_status(package.status_stage, package.status, b"io_error\n");
            return;
        }
    };
    if !publish_status(package.status_stage, package.status, b"checking\n") {
        unsafe { platform::fs_close(fd) };
        return;
    }
    let result = stage_package(package, fd);
    slot.deployed |= result.is_ok();
    let status = match result {
        Ok(()) => b"verified\n".as_slice(),
        Err(IntakeError::Io | IntakeError::Missing) => b"io_error\n",
        Err(IntakeError::Rejected) => b"unverified\n",
    };
    if publish_status(package.status_stage, package.status, status)
        && matches!(result, Ok(()) | Err(IntakeError::Rejected))
    {
        unlink_if_present(package.claimed);
    }
}

fn process_load(
    package: &ApprovedPackage,
    index: usize,
    slot: &mut WorkerSlot,
    driver_ready: bool,
) {
    let Ok(Some(request)) = read_request(package.load_request) else { return; };
    if !save_enabled(package, true) {
        publish_result(package, request, b"io_error\n");
        unlink_if_present(package.load_request);
        return;
    }
    if !publish_result(package, request, b"checking\n") {
        return;
    }
    slot.request = request;
    let ready = if !driver_ready {
        Err(b"driver_unavailable\n".as_slice())
    } else {
        verify_deployment(package, slot)
    };
    match ready {
        Ok(resident) => {
            queue_ui(index, package, slot, Pending::Enable, Action::Enable(resident), request);
            if !matches!(slot.pending, Pending::Enable) {
                finish_load(package, slot, Some(b"io_error\n"), false);
            }
        }
        Err(status) => finish_load(package, slot, Some(status), false),
    }
}

fn verify_deployment(
    package: &ApprovedPackage,
    slot: &mut WorkerSlot,
) -> Result<Resident, &'static [u8]> {
    let verification = verify_file(package.published, &package.archive, None)
        .and_then(|()| verify_file(package.module_path, &package.module, None));
    if let Err(error) = verification {
        return Err(match error {
            IntakeError::Missing => {
                slot.deployed = false;
                b"delivery_required\n"
            }
            IntakeError::Io => b"io_error\n",
            IntakeError::Rejected => b"unverified\n",
        });
    }
    if !ensure_directory(b"/data/cube\0")
        || !ensure_directory(package.data_directory)
        || !ensure_directory(package.settings_directory)
    {
        return Err(b"io_error\n");
    }
    if matches!(slot.registration, Registration::Rejected) {
        return Err(b"registration_failed\n");
    }
    if !slot.protects_resources {
        if !package.resources.prepare(package.published) {
            return Err(b"io_error\n");
        }
        slot.prepared_resources = true;
    }
    if matches!(slot.registration, Registration::NotLoaded) {
        #[cfg(not(chaos_lvgl8))]
        { slot.registration = load_verified(package.module_path, package.load_name, package.id); }
        #[cfg(chaos_lvgl8)]
        { slot.registration = platform::native_modules::load_cube(
            package.module_path, package.id, package.module.size, &package.module.digest,
        ); }
    }
    match slot.registration {
        Registration::Accepted(resident) => Ok(resident),
        Registration::Rejected => Err(b"registration_failed\n"),
        Registration::NotLoaded => Err(b"load_failed\n"),
    }
}

fn finish_load(
    package: &ApprovedPackage,
    slot: &mut WorkerSlot,
    status: Option<&'static [u8]>,
    keep: bool,
) {
    slot.pending = Pending::FinishLoad { status, keep };
    if slot.prepared_resources {
        let finished = if keep {
            package.resources.commit()
        } else {
            package.resources.rollback()
        };
        if !finished {
            return;
        }
        slot.prepared_resources = false;
    }
    if status.is_none_or(|value| publish_result(package, slot.request, value))
        && unlink_if_present(package.load_request)
    {
        slot.pending = Pending::Idle;
    }
}

fn queue_ui(
    index: usize,
    package: &ApprovedPackage,
    slot: &mut WorkerSlot,
    pending: Pending,
    action: Action,
    request: Request,
) {
    if publish_result(package, request, b"waiting_ui\n") && cube_runtime::submit(index, action) {
        slot.pending = pending;
        slot.request = request;
    }
}

fn finish_cleanup(package: &ApprovedPackage, slot: &mut WorkerSlot) {
    slot.pending = Pending::Cleanup;
    if !remove_deployment(package) {
        publish_result(package, slot.request, b"disabled_cleanup_pending\n");
    } else if publish_result(package, slot.request, b"disabled\n") && unlink_if_present(package.disable_request) {
        slot.deployed = false;
        slot.pending = Pending::Idle;
    }
}

fn finish_stop(package: &ApprovedPackage, slot: &mut WorkerSlot, status: &'static [u8]) {
    slot.pending = Pending::FinishStop(status);
    if publish_result(package, slot.request, status) && unlink_if_present(package.disable_request) {
        slot.pending = Pending::Idle;
    }
}

fn remove_deployment(package: &ApprovedPackage) -> bool {
    // These paths belong to this deployment. The module's settings and data
    // live elsewhere. The disable request remains until all removals succeed.
    let mut removed = true;
    for path in [
        package.load_request,
        package.inbox,
        package.claimed,
        package.stage,
        package.module_stage,
        package.published,
        package.module_path,
        package.status_stage,
        package.status,
    ] {
        removed &= unlink_if_present(path);
    }
    package.resources.remove(package.data_directory) && removed
}

fn request_state(path: &[u8]) -> Option<bool> {
    let fd = open(path, READ);
    if fd >= 0 {
        close(fd).ok().map(|()| true)
    } else {
        missing_file(fd).then_some(false)
    }
}

fn read_request(path: &[u8]) -> Result<Option<Request>, IntakeError> {
    let fd = open(path, READ);
    if fd < 0 {
        return if missing_file(fd) { Ok(None) } else { Err(IntakeError::Io) };
    }
    let mut data = [0u8; 18];
    let mut total = 0;
    let result = loop {
        if total == data.len() { break Err(IntakeError::Rejected); }
        let remaining = &mut data[total..];
        let read = unsafe { platform::fs_read(fd, remaining.as_mut_ptr().cast(), remaining.len() as u32) };
        if read < 0 || read as usize > remaining.len() { break Err(IntakeError::Io); }
        if read == 0 {
            break match &data[..total] {
                b"" | b"1" | b"load" | b"stop" | b"load\n" | b"stop\n" | b"load\r\n" | b"stop\r\n" => Ok(Some(Request::Local)),
                [token @ .., b'\n'] if token.len() == 16 && token.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) => {
                    Ok(Some(Request::Phone(token.try_into().unwrap())))
                }
                _ => Err(IntakeError::Rejected),
            };
        }
        total += read as usize;
    };
    close(fd).and(result)
}

fn publish_result(package: &ApprovedPackage, request: Request, status: &[u8]) -> bool {
    // The generated catalog is const and can have distinct promotions at
    // different call sites. Match its unique stable ID, not storage identity.
    if let Some(index) = APPROVED_PACKAGES.iter().position(|p| p.id == package.id) {
        let code = match status {
            b"io_error\n" => 1,
            b"delivery_required\n" => 2,
            b"unverified\n" => 3,
            b"driver_unavailable\n" | b"load_failed\n" | b"registration_failed\n" | b"activation_failed\n" => 4,
            b"deactivation_failed\n" => 5,
            b"restart_required\n" => 6,
            _ => 0,
        };
        RESULTS[index].store(code, Ordering::Release);
    }
    match request {
        Request::Local => publish_status(package.load_result_stage, package.load_result, status),
        Request::Phone(token) => {
            let mut reply = [0u8; 64];
            let end = 17 + status.len();
            reply[..16].copy_from_slice(&token);
            reply[16] = b' ';
            reply[17..end].copy_from_slice(status);
            publish_status(package.load_result_stage, package.load_result, &reply[..end])
        }
    }
}

fn outcome_status(outcome: Outcome) -> &'static [u8] {
    match outcome {
        Outcome::Active => b"active\n",
        Outcome::Disabled => b"disabled\n",
        Outcome::ActivationFailed => b"activation_failed\n",
        Outcome::DeactivationFailed => b"deactivation_failed\n",
        Outcome::RestartRequired => b"restart_required\n",
    }
}

fn stage_package(package: &ApprovedPackage, input: i32) -> Result<(), IntakeError> {
    let result = create_stage(package.stage).and_then(|staged| {
        let copy = CopySpan {
            fd: staged,
            start: 0,
            end: package.archive.size,
        };
        let result = verify_bytes(&package.archive, input, Some(copy));
        close(staged).and(result)
    });
    let result = close(input)
        .and(result)
        .and_then(|()| stage_module(package).map_err(|_| IntakeError::Io));
    // Publish the digest-named image first. Updating an archive cannot overwrite
    // another version's image, even when the final rename needs retrying.
    if result.is_ok()
        && rename_path(package.module_stage, package.module_path)
        && rename_path(package.stage, package.published)
    {
        return Ok(());
    }
    unlink_if_present(package.stage);
    unlink_if_present(package.module_stage);
    result.and(Err(IntakeError::Io))
}

fn stage_module(package: &ApprovedPackage) -> Result<(), IntakeError> {
    let staged = create_stage(package.module_stage)?;
    let copy = CopySpan {
        fd: staged,
        start: package.module_offset,
        end: package.module_offset + package.module.size,
    };
    let result = verify_file(package.stage, &package.archive, Some(copy));
    close(staged).and(result)?;
    verify_file(package.module_stage, &package.module, None)
}

fn create_stage(path: &[u8]) -> Result<i32, IntakeError> {
    if !unlink_if_present(path) {
        return Err(IntakeError::Io);
    }
    let fd = open(path, WRITE);
    if fd < 0 {
        return Err(IntakeError::Io);
    }
    Ok(fd)
}

fn verify_file(
    path: &[u8],
    artifact: &Artifact,
    copy: Option<CopySpan>,
) -> Result<(), IntakeError> {
    let fd = open(path, READ);
    if fd < 0 {
        return Err(if missing_file(fd) {
            IntakeError::Missing
        } else {
            IntakeError::Io
        });
    }
    let result = verify_bytes(artifact, fd, copy);
    close(fd).and(result)
}

fn verify_bytes(
    artifact: &Artifact,
    input: i32,
    copy: Option<CopySpan>,
) -> Result<(), IntakeError> {
    let mut digest = Sha256::new();
    let mut bytes = [0u8; 512];
    let mut received = 0;
    loop {
        let count =
            unsafe { platform::fs_read(input, bytes.as_mut_ptr().cast(), bytes.len() as u32) };
        if count == 0 {
            break;
        }
        if count < 0 || count as usize > bytes.len() {
            return Err(IntakeError::Io);
        }
        let next = received + count as usize;
        if next > artifact.size {
            return Err(IntakeError::Rejected);
        }
        let chunk = &bytes[..count as usize];
        digest.update(chunk);
        if let Some(span) = &copy {
            let start = span.start.max(received);
            let end = span.end.min(next);
            if start < end
                && !unsafe { io::fs_write_all(span.fd, &chunk[start - received..end - received]) }
            {
                return Err(IntakeError::Io);
            }
        }
        received = next;
    }
    let calculated: [u8; 32] = digest.finalize().into();
    if received != artifact.size || calculated != artifact.digest {
        return Err(IntakeError::Rejected);
    }
    Ok(())
}

fn publish_status(stage: &[u8], path: &[u8], message: &[u8]) -> bool {
    let Ok(fd) = create_stage(stage) else {
        return false;
    };
    let wrote = unsafe { io::fs_write_all(fd, message) };
    close(fd).is_ok() && wrote && rename_path(stage, path)
}

fn open(path: &[u8], flags: i32) -> i32 {
    unsafe { platform::fs_open(path.as_ptr(), flags, 0o600) }
}

fn close(fd: i32) -> Result<(), IntakeError> {
    if unsafe { platform::fs_close(fd) } == 0 {
        Ok(())
    } else {
        Err(IntakeError::Io)
    }
}
