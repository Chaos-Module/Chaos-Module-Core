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

const POLL_US: u32 = 1_000_000;
const READ: i32 = platform::O_RDONLY | FS_O_NOFOLLOW;
const WRITE: i32 = platform::O_WRONLY | platform::O_CREAT | platform::O_TRUNC | FS_O_NOFOLLOW;
const CATALOG_PATH: &[u8] = b"/data/chaos/cube.catalog\0";
const CATALOG_STAGE: &[u8] = b"/data/chaos/cube.catalog.stage\0";
const STATUS_PATH: &[u8] = b"/data/chaos/cube.status\0";
const STATUS_STAGE: &[u8] = b"/data/chaos/cube.status.stage\0";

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

#[derive(Clone, Copy)]
struct WorkerSlot {
    registration: Registration,
    pending: Pending,
    prepared_resources: bool,
    protects_resources: bool,
    deployed: bool,
    restart_required: bool,
}

#[derive(Clone, Copy)]
enum Pending {
    Idle,
    Enable,
    Disable,
    Cleanup,
    FinishLoad { status: Option<&'static [u8]>, keep: bool },
}

#[derive(Clone, Copy)]
enum IntakeError {
    Io,
    Missing,
    Rejected,
}

#[derive(Clone, Copy, PartialEq, Eq)]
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
    }; COUNT];
    unlink_if_present(CATALOG_PATH);
    unlink_if_present(STATUS_PATH);
    for (package, slot) in APPROVED_PACKAGES.iter().zip(&mut slots) {
        unlink_if_present(package.load_result);
        slot.deployed = request_state(package.published) == Some(true)
            && request_state(package.module_path) == Some(true);
    }
    let mut catalog_published = false;
    let mut published = None;
    loop {
        for (index, (package, slot)) in APPROVED_PACKAGES.iter().zip(&mut slots).enumerate() {
            process_package(index, package, slot, driver_ready);
        }
        let states = core::array::from_fn(|index| slots[index].state());
        if published != Some(states) && publish_snapshot(&states) {
            published = Some(states);
        }
        if !catalog_published && published.is_some() && driver_ready {
            catalog_published = publish_status(CATALOG_STAGE, CATALOG_PATH, CATALOG);
        }
        delay(POLL_US);
    }
}

fn publish_snapshot(states: &[ModuleState; COUNT]) -> bool {
    let Ok(fd) = create_stage(STATUS_STAGE) else { return false; };
    let write = |body: &[u8]| unsafe { io::fs_write_all(fd, body) };
    let wrote = write(b"chaos-cube-status 1\n")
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
    close(fd).is_ok() && wrote && rename_path(STATUS_STAGE, STATUS_PATH)
}

fn process_package(
    index: usize,
    package: &ApprovedPackage,
    slot: &mut WorkerSlot,
    driver_ready: bool,
) {
    let stop_requested = request_state(package.disable_request);
    let disabling = stop_requested == Some(true);
    let path = match slot.pending {
        Pending::Idle => None,
        Pending::Enable => Some(package.load_request),
        Pending::Disable => Some(package.disable_request),
        Pending::Cleanup => {
            finish_cleanup(package, slot);
            return;
        }
        Pending::FinishLoad { status, keep } => {
            if disabling {
                queue_ui(index, package, slot, Pending::Disable, Action::Disable);
            } else {
                finish_load(package, slot, status, keep);
            }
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
            } else if publish_result(package, outcome_status(outcome)) {
                unlink_if_present(path);
            }
            return;
        }
        let cancel = match slot.pending {
            Pending::Enable => disabling || request_state(path) == Some(false),
            Pending::Disable => stop_requested == Some(false),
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
        publish_result(package, b"cancelled\n");
    }
    if disabling {
        queue_ui(index, package, slot, Pending::Disable, Action::Disable);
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
    if request_state(package.load_request) != Some(true) || !publish_result(package, b"checking\n")
    {
        return;
    }
    let ready = if !driver_ready {
        Err(b"driver_unavailable\n".as_slice())
    } else {
        verify_deployment(package, slot)
    };
    match ready {
        Ok(resident) => {
            queue_ui(index, package, slot, Pending::Enable, Action::Enable(resident));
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
    if status.is_none_or(|value| publish_result(package, value))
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
) {
    if publish_result(package, b"waiting_ui\n") && cube_runtime::submit(index, action) {
        slot.pending = pending;
    }
}

fn finish_cleanup(package: &ApprovedPackage, slot: &mut WorkerSlot) {
    slot.pending = Pending::Cleanup;
    if !remove_deployment(package) {
        publish_result(package, b"disabled_cleanup_pending\n");
    } else if publish_result(package, b"disabled\n") && unlink_if_present(package.disable_request) {
        slot.deployed = false;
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

fn publish_result(package: &ApprovedPackage, status: &[u8]) -> bool {
    publish_status(package.load_result_stage, package.load_result, status)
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
