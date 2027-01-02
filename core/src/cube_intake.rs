//! Stage reviewed Cube packages and their native images in the Core worker.
//! Bundles are pinned by hash. Only a designated external slot accepts signed updates.

#[cfg(chaos_connect_plugin)]
#[path = "cube_dispatch.rs"]
mod dispatch;
#[cfg(chaos_connect_plugin)]
#[path = "cube_plugin.rs"]
mod plugin;
#[cfg(chaos_connect_plugin)]
pub(crate) use plugin::{plugin_accept, plugin_catalog, plugin_revision, plugin_state};
#[path = "cube_resources.rs"]
mod resources;
#[cfg(feature = "signed-updates")]
#[path = "cube_signature.rs"]
mod signature;
#[path = "cube_storage.rs"]
mod storage;
#[cfg(feature = "signed-updates")]
#[path = "cube_update_state.rs"]
mod update_state;
#[cfg(feature = "signed-updates")]
#[path = "cube_updates.rs"]
mod updates;

use crate::{
    cube_abi::{Registration, Resident},
    cube_runtime::{self, Action, Outcome},
    generated_symbols::FS_O_NOFOLLOW,
    io, platform,
};
use core::sync::atomic::{AtomicU8, Ordering};
#[cfg(not(chaos_lvgl8))]
use platform::cube_registration::{load_verified, register_device};
use platform::directory::ensure_directory;
use platform::native_modules::{delay, missing_file, rename_path, unlink_if_present};
use resources::ResourcePlan;
use sha2::{Digest, Sha256};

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
    role: u8,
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
    /// Installer asset carrying this exact approved archive, when bundled.
    bundled: Option<fn() -> &'static [u8]>,
    legacy: &'static [&'static [u8]],
    id: &'static [u8],
    name: &'static [u8],
    version: &'static [u8],
    #[cfg(not(chaos_lvgl8))]
    load_name: &'static [u8],
    archive: Artifact,
    module: Artifact,
    module_offset: usize,
    resources: ResourcePlan,
}

impl ApprovedPackage {
    // Only this target's detached approval may start after verified delivery.
    // Arbitrary unbundled Cubes still need an explicit load request.
    fn detached(&self) -> bool {
        self.role == 4 && self.bundled.is_none()
    }
}

#[cfg(chaos_target_generated)]
pub(crate) fn extension_slot() -> Option<usize> {
    APPROVED_PACKAGES.iter().position(ApprovedPackage::detached)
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

#[cfg(chaos_target_generated)]
#[path = "cube_startup.rs"]
pub(crate) mod startup;
#[cfg(chaos_target_generated)]
pub(crate) static FIRST_RUN: startup::Batch<COUNT> = startup::Batch::new();

#[cfg(chaos_target_generated)]
pub(crate) fn initializing() -> bool {
    STARTUP_PROGRESS && FIRST_RUN.expected()
}

#[cfg(chaos_target_generated)]
pub(crate) fn initialization_progress(active: impl Fn(usize) -> bool) -> Option<startup::Progress> {
    if !initializing() {
        return None;
    }
    FIRST_RUN
        .pending(COUNT.min(u8::MAX as usize) as u8)
        .or_else(|| FIRST_RUN.progress(active))
}

#[cfg(chaos_target_generated)]
pub(crate) fn arm_initialization() {
    if STARTUP_PROGRESS && crate::agreement::accepted() {
        FIRST_RUN.arm();
        #[cfg(chaos_application_service)]
        crate::screen_timeout::transfer::begin_initialization();
    }
}

#[cfg(chaos_target_generated)]
pub(crate) fn finish_initialization() {
    FIRST_RUN.dismiss();
    #[cfg(chaos_application_service)]
    crate::screen_timeout::transfer::finish_initialization();
}

#[cfg(chaos_target_generated)]
fn begin_initialization(slots: &[WorkerSlot]) {
    // prepare() has already resolved storage, deployment and preferences.
    // An approved archive alone does not mean this slot will auto-start.
    let any = FIRST_RUN.begin(|i| slots[i].auto);
    #[cfg(chaos_application_service)]
    if any {
        crate::screen_timeout::transfer::begin_initialization();
    } else {
        crate::screen_timeout::transfer::finish_initialization();
    }
}

#[cfg(chaos_target_generated)]
pub(crate) fn service_role(index: usize) -> u8 {
    APPROVED_PACKAGES.get(index).map_or(0, |p| p.role)
}

/// Stable, NUL-terminated identity, independent of this build's package order.
#[cfg(chaos_target_generated)]
pub(crate) fn module_id(index: usize) -> Option<&'static [u8]> {
    APPROVED_PACKAGES.get(index).map(|p| p.id)
}

pub(crate) fn update_revision() -> u32 {
    #[cfg(feature = "signed-updates")]
    {
        updates::revision()
    }
    #[cfg(not(feature = "signed-updates"))]
    {
        0
    }
}

pub(crate) fn update_waiting(index: usize) -> bool {
    #[cfg(feature = "signed-updates")]
    {
        extension_slot() == Some(index) && updates::display().is_some_and(|v| v[32] != 0)
    }
    #[cfg(not(feature = "signed-updates"))]
    {
        let _ = index;
        false
    }
}

/// Only the selected image's signed routes are exposed to the active page owner.
#[cfg(chaos_target_generated)]
pub(crate) fn extension_pages() -> [u8; 16] {
    #[cfg(feature = "signed-updates")]
    {
        let Some(view) = updates::display() else {
            return [0; 16];
        };
        if view[0] != 0 {
            return view[16..32].try_into().unwrap();
        }
    }
    core::array::from_fn(|i| EXTENSION_PAGES.get(i).copied().unwrap_or(0) as u8)
}

/// Copy the version. No pointer into mutable worker storage crosses the UI boundary.
pub(crate) fn module_version(index: usize) -> Option<[u8; 16]> {
    let package = APPROVED_PACKAGES.get(index)?;
    #[cfg(feature = "signed-updates")]
    if package.detached() {
        let view = updates::display()?;
        if view[0] != 0 {
            return Some(view[..16].try_into().unwrap());
        }
    }
    let mut bytes = [0; 16];
    bytes
        .get_mut(..package.version.len())?
        .copy_from_slice(package.version);
    Some(bytes)
}

/// Prepare only this approved module's private settings directory.
pub(crate) fn prepare_configuration_directory(index: usize) -> bool {
    let Some(p) = APPROVED_PACKAGES.get(index) else {
        return false;
    };
    [
        b"/data/cube\0".as_slice(),
        p.data_directory,
        p.settings_directory,
    ]
    .iter()
    .all(|p| platform::directory::ensure_directory(p))
}

pub(crate) fn configuration_directory(index: usize) -> Option<&'static [u8]> {
    APPROVED_PACKAGES.get(index).map(|p| p.settings_directory)
}

#[cfg(all(not(chaos_lvgl8), chaos_target_generated))]
pub(crate) fn legacy_setting(index: usize, slot: u32) -> Option<&'static [u8]> {
    APPROVED_PACKAGES
        .get(index)?
        .legacy
        .get(slot as usize)
        .copied()
}

/// The approved catalog entry a ChaosConnect peer may ask for.
pub(crate) fn connect_module(index: usize) -> Option<crate::connect::Module> {
    let package = APPROVED_PACKAGES.get(index)?;
    // This transport has an exact-length, static allowlist contract. A key ID
    // in the external slot is not an archive hash or a phone upload permit.
    if package.detached() {
        return None;
    }
    Some(crate::connect::Module {
        id: &package.id[..package.id.len() - 1],
        length: package.archive.size as u32,
    })
}

pub(crate) fn connect_mailbox(mailbox: crate::connect::Mailbox) -> Option<&'static [u8]> {
    use crate::connect::Mailbox::*;
    match mailbox {
        Catalog => Some(CATALOG_PATH),
        StatusSnapshot => Some(STATUS_PATH),
        StatusRequest => Some(STATUS_REQUEST),
        StatusReply => Some(STATUS_REPLY),
        Incoming(index) => Some(APPROVED_PACKAGES.get(index)?.inbox),
        Load(index) => Some(APPROVED_PACKAGES.get(index)?.load_request),
        Stop(index) => Some(APPROVED_PACKAGES.get(index)?.disable_request),
        Result(index) => Some(APPROVED_PACKAGES.get(index)?.load_result),
    }
}

#[cfg(chaos_connect_plugin)]
static NOTICES: dispatch::Notices<COUNT> = dispatch::Notices::new();

/// A notification only schedules a check. process_package still validates
/// the request, digest, lifecycle state and owner as for a regular scan.
#[cfg(chaos_connect_plugin)]
pub(crate) fn connect_published(destination: crate::connect::Mailbox) {
    use crate::connect::Mailbox::*;
    match destination {
        Incoming(i) | Load(i) | Stop(i) => NOTICES.post(Some(i)),
        StatusRequest => NOTICES.post(None),
        _ => {}
    }
}

#[cfg(chaos_connect_plugin)]
pub(crate) fn ui_finished(index: usize) {
    NOTICES.post(Some(index));
}

#[cfg(chaos_connect_plugin)]
fn activity() -> dispatch::Activity {
    use crate::connect::transport::{status, Status};
    if crate::connect::plugin::online() {
        return dispatch::Activity::Connected;
    }
    match status() {
        Status::Connected => dispatch::Activity::Connected,
        Status::Starting | Status::Listening => dispatch::Activity::Listening,
        _ => dispatch::Activity::Off,
    }
}

struct WorkerSlot<'a> {
    package: &'a ApprovedPackage,
    #[cfg(feature = "signed-updates")]
    update: Option<&'a mut updates::Update>,
    registration: Registration,
    pending: Pending,
    prepared_resources: bool,
    protects_resources: bool,
    /// Temporary stop owns the UI mailbox, never a user close/remove request.
    suspending: bool,
    deployed: bool,
    storage_ready: bool,
    restart_required: bool,
    request: Request,
    finished: u8,
    watch_failed: bool,
    /// Persisted switch preference. `None` keeps an unreadable file untouched.
    enabled: Option<bool>,
    /// One-shot default enable of a bundled package at this boot.
    auto: bool,
}

#[derive(Clone, Copy)]
enum Pending {
    Idle,
    Enable,
    Close,
    Remove,
    Cleanup,
    FinishLoad {
        status: Option<&'static [u8]>,
        keep: bool,
    },
    FinishStop(&'static [u8]),
}

#[derive(Clone, Copy)]
enum IntakeError {
    Io,
    Missing,
    Rejected,
    #[cfg(feature = "signed-updates")]
    Superseded,
    #[cfg(feature = "signed-updates")]
    HostTooOld,
}

#[derive(Clone, Copy)]
enum Request {
    Automatic,
    Local,
    Phone([u8; 16]),
    WatchStart,
    WatchClose,
    WatchRemove,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum ModuleState {
    Starting,
    Unavailable,
    Disabled,
    Installed,
    Working,
    Active,
    CleanupPending,
    RestartRequired,
    StopFailed,
}

const WATCH_START: u8 = 0x40;
const WATCH_REMOVE: u8 = 0x20;
const WATCH_STOP: u8 = 0x80;
const WATCH_BITS: u8 = WATCH_START | WATCH_REMOVE | WATCH_STOP;
static WATCH_STATES: [AtomicU8; COUNT] = [const { AtomicU8::new(0) }; COUNT];

/// The watch-side switch position on a module detail page.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Switch {
    On,
    Off,
    Enabling,
    Disabling,
}

pub(crate) fn watch_module(index: usize) -> Option<(&'static [u8], ModuleState)> {
    let package = APPROVED_PACKAGES.get(index)?;
    let value = WATCH_STATES[index].load(Ordering::Acquire);
    let pending = value & WATCH_BITS;
    let view = match value & !WATCH_BITS {
        x if x == ModuleState::CleanupPending as u8 => ModuleState::CleanupPending,
        _ if pending != 0 => ModuleState::Working,
        x if x == ModuleState::Disabled as u8 => ModuleState::Disabled,
        x if x == ModuleState::Installed as u8 => ModuleState::Installed,
        x if x == ModuleState::Working as u8 => ModuleState::Working,
        x if x == ModuleState::Active as u8 => ModuleState::Active,
        x if x == ModuleState::RestartRequired as u8 => ModuleState::RestartRequired,
        x if x == ModuleState::StopFailed as u8 => ModuleState::StopFailed,
        x if x == ModuleState::Unavailable as u8 => ModuleState::Unavailable,
        _ => ModuleState::Starting,
    };
    Some((package.name, view))
}

/// The switch the detail page may show. `None` means this module cannot be
/// switched from the watch because no verified deployment is on the device.
pub(crate) fn watch_switch(index: usize) -> Option<Switch> {
    let value = WATCH_STATES.get(index)?.load(Ordering::Acquire);
    let pending = value & WATCH_BITS;
    if pending & (WATCH_STOP | WATCH_REMOVE) != 0 {
        return Some(Switch::Disabling);
    }
    if pending & WATCH_START != 0 {
        return Some(Switch::Enabling);
    }
    match value {
        x if x == ModuleState::Active as u8 || x == ModuleState::StopFailed as u8 => {
            Some(Switch::On)
        }
        x if x == ModuleState::Installed as u8 => Some(Switch::Off),
        _ => None,
    }
}

/// True while the module has a deployment, i.e. it belongs in the watch list.
/// Deleting a deployment removes the module from the list instead of leaving a
/// placeholder row that cannot be used.
pub(crate) fn deployed_module(index: usize) -> bool {
    watch_module(index).is_some_and(|(_, state)| state != ModuleState::Disabled)
}

fn update_watch(index: usize, change: impl Fn(u8) -> Option<u8>) -> bool {
    if !modules_allowed() {
        return false;
    }
    let Some(state) = WATCH_STATES.get(index) else {
        return false;
    };
    let changed = state
        .try_update(Ordering::AcqRel, Ordering::Acquire, change)
        .is_ok();
    #[cfg(chaos_connect_plugin)]
    if changed {
        NOTICES.post(Some(index));
    }
    changed
}

pub(crate) fn request_watch_start(index: usize) -> bool {
    update_watch(index, |value| {
        (value == ModuleState::Installed as u8).then_some(value | WATCH_START)
    })
}

pub(crate) fn request_watch_stop(index: usize) -> bool {
    update_watch(index, |value| {
        [
            ModuleState::Active as u8,
            ModuleState::Installed as u8,
            ModuleState::StopFailed as u8,
        ]
        .contains(&value)
        .then_some(value | WATCH_STOP)
    })
}

pub(crate) fn request_watch_remove(index: usize) -> bool {
    update_watch(index, |value| {
        [
            ModuleState::Active as u8,
            ModuleState::Installed as u8,
            ModuleState::StopFailed as u8,
        ]
        .contains(&value)
        .then_some(value | WATCH_REMOVE)
    })
}

impl ModuleState {
    pub(crate) fn can_remove(self) -> bool {
        matches!(self, Self::Active | Self::Installed | Self::StopFailed)
    }
}

/// Whether a bundled deployment may start by itself on this boot.
fn desired_enabled(package: &ApprovedPackage) -> Option<bool> {
    let fd = open(package.enabled_path, READ);
    if fd < 0 {
        // A detached approval has no installer asset. A missing preference
        // only permits start after delivery and complete archive verification.
        return missing_file(fd).then_some(package.bundled.is_some() || package.detached());
    }
    let mut value = [0u8; 2];
    let count = unsafe { platform::fs_read(fd, value.as_mut_ptr().cast(), 2) };
    let closed = close(fd).is_ok();
    if !closed || count <= 0 {
        return None;
    }
    match &value[..count as usize] {
        [b'1'] => Some(true),
        [b'0'] => Some(false),
        // Unreadable content blocks automatic enabling; the switch still works.
        _ => None,
    }
}

fn save_enabled(package: &ApprovedPackage, slot: &mut WorkerSlot, enabled: bool) -> bool {
    if slot.enabled == Some(enabled) {
        return true; // Never rewrite an unchanged preference.
    }
    if publish_status(
        package.enabled_stage,
        package.enabled_path,
        if enabled { b"1" } else { b"0" },
    ) {
        slot.enabled = Some(enabled);
        true
    } else {
        false
    }
}

impl WorkerSlot<'_> {
    fn prepare(&mut self) {
        storage::prepare(self.package, self);
        #[cfg(feature = "signed-updates")]
        if self.storage_ready {
            if let Some(update) = self.update.as_deref_mut() {
                let enabled = self.enabled == Some(true);
                match update.restore(self.package, self.deployed, enabled) {
                    Ok(deployed) => {
                        self.deployed = deployed;
                        self.auto = enabled && deployed;
                    }
                    Err(_) => {
                        self.storage_ready = false;
                        self.auto = false;
                    }
                }
            }
        }
    }

    fn snapshot(&self) -> ModuleState {
        #[cfg(feature = "signed-updates")]
        if self
            .update
            .as_deref()
            .is_some_and(updates::Update::waiting_restart)
            && matches!(self.pending, Pending::Idle)
        {
            return ModuleState::RestartRequired;
        }
        self.state()
    }

    fn state(&self) -> ModuleState {
        if !self.storage_ready {
            return ModuleState::Unavailable;
        }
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
        // The Thumb verifier and 20 slots reach 15 KiB in the ARM stack
        // watermark test. Leave room for native IO and the 64-slot maximum.
        #[cfg(feature = "signed-updates")]
        let launch =
            || platform::native_modules::spawn_with_stack(b"chaos.cube\0", worker, 24 * 1024);
        #[cfg(not(feature = "signed-updates"))]
        let launch = || platform::native_modules::spawn(b"chaos.cube\0", worker);
        if !timer.is_null() && launch() > 0 {
            return;
        }
        if !timer.is_null() {
            platform::lv_timer_del(timer);
        }
        // No worker can publish a startup batch on this path.
        #[cfg(all(chaos_n67, chaos_target_generated))]
        finish_initialization();
        for state in &WATCH_STATES {
            state.store(ModuleState::Unavailable as u8, Ordering::Release);
        }
    }
}

#[cfg(chaos_target_generated)]
pub(crate) fn agreement_changed() {
    #[cfg(chaos_connect_plugin)]
    NOTICES.post(None);
}

#[cfg(chaos_target_generated)]
const CONSENT: &[u8] = b"/data/chaos/agreement.cfg\0";

// Read once before publishing the application so repeat launches do not
// briefly show the gate while waiting for the package worker.
#[cfg(chaos_target_generated)]
pub(crate) fn restore_agreement() {
    let mut saved = [0u8; 33];
    let n = unsafe { io::chaos_fs_read(CONSENT.as_ptr(), saved.as_mut_ptr(), 33) };
    crate::agreement::restore(
        n == 32 && saved[..32] == Sha256::digest(crate::agreement::TEXT.as_bytes())[..],
    );
}

pub(crate) fn modules_allowed() -> bool {
    #[cfg(chaos_target_generated)]
    {
        crate::agreement::accepted()
    }
    #[cfg(not(chaos_target_generated))]
    {
        true
    }
}

#[path = "cube_consent.rs"]
mod consent;

extern "C" fn worker(_: i32, _: *mut *mut u8) -> i32 {
    #[cfg(not(chaos_lvgl8))]
    let driver_ready = register_device();
    #[cfg(chaos_lvgl8)]
    let driver_ready = true; // The staged backend reads the descriptor from its own allocation.
    #[cfg(feature = "signed-updates")]
    let mut detached = APPROVED_PACKAGES
        .iter()
        .find(|p| p.detached())
        .map(updates::Update::new);
    let mut slots: [WorkerSlot; COUNT] = core::array::from_fn(|index| WorkerSlot {
        package: &APPROVED_PACKAGES[index],
        #[cfg(feature = "signed-updates")]
        update: None,
        registration: Registration::NotLoaded,
        pending: Pending::Idle,
        prepared_resources: false,
        protects_resources: false,
        suspending: false,
        deployed: false,
        storage_ready: false,
        restart_required: false,
        request: Request::Local,
        finished: 0,
        watch_failed: false,
        enabled: None,
        auto: false,
    });
    #[cfg(feature = "signed-updates")]
    if let Some(slot) = slots.iter_mut().find(|slot| slot.package.detached()) {
        slot.update = detached.as_mut();
    }
    unlink_if_present(STATUS_PATH);
    unlink_if_present(STATUS_REPLY);
    for slot in &mut slots {
        slot.prepare();
    }
    #[cfg(chaos_target_generated)]
    if STARTUP_PROGRESS && modules_allowed() {
        // Every injection initializes only the Cubes that actually need a
        // start. Full uses bundled archives; Little uses delivered Cubes.
        begin_initialization(&slots);
    }
    unlink_if_present(CATALOG_PATH);
    storage::collect_legacy_images(&slots);
    let mut catalog_published = false;
    let mut published = None;
    #[cfg(chaos_target_generated)]
    let mut first_consent = STARTUP_PROGRESS && !modules_allowed();
    #[cfg(chaos_connect_plugin)]
    let mut targeted_rounds = 0u8;
    loop {
        #[cfg(chaos_target_generated)]
        if crate::agreement::pending() {
            crate::agreement::flush(
                || {
                    if !publish_status(
                        b"/data/chaos/agreement.cfg.stage\0",
                        CONSENT,
                        &Sha256::digest(crate::agreement::TEXT.as_bytes()),
                    ) {
                        return false;
                    }
                    if first_consent {
                        first_consent = false;
                        begin_initialization(&slots);
                    }
                    true
                },
                || unlink_if_present(CONSENT),
            );
            // A consent change affects every slot, even on a targeted wakeup.
            #[cfg(chaos_connect_plugin)]
            {
                targeted_rounds = 0;
            }
        }
        #[cfg(chaos_target_generated)]
        let stopping = crate::agreement::stopping();
        #[cfg(chaos_target_generated)]
        if stopping && initializing() {
            finish_initialization();
        }
        #[cfg(not(chaos_target_generated))]
        let stopping = false;
        let mut stopped = true;
        for (index, (package, slot)) in APPROVED_PACKAGES.iter().zip(&mut slots).enumerate() {
            #[cfg(chaos_connect_plugin)]
            if !NOTICES.take(index) && targeted_rounds != 0 {
                continue;
            }
            if !slot.storage_ready {
                slot.prepare();
            }
            #[cfg(chaos_connect_plugin)]
            if !stopping { plugin::process(index, package, slot); }
            if stopping {
                stopped &= consent::suspend(index, slot, driver_ready);
            } else if slot.storage_ready && modules_allowed() {
                process_package(index, package, slot, driver_ready);
                // The FIFO worker can outrank LVGL. Let the owner drain startup
                // registrations even when all archives are smaller than a slice.
                #[cfg(feature = "signed-updates")]
                if (published.is_none() || initializing()) && index + 1 < COUNT {
                    delay(1_000);
                }
            }
            let state = slot.state();
            #[cfg(chaos_target_generated)]
            if initializing() {
                let done = match state {
                    ModuleState::Active => Some(true),
                    ModuleState::Working if !slot.restart_required => None,
                    _ if slot.auto && slot.storage_ready => None,
                    _ => Some(false),
                };
                FIRST_RUN.observe(index, matches!(slot.pending, Pending::Enable), done);
            }
            if state == ModuleState::Disabled {
                slot.watch_failed = false;
            }
            let view = if slot.watch_failed
                && matches!(state, ModuleState::Active | ModuleState::Installed)
            {
                ModuleState::StopFailed
            } else {
                state
            };
            #[cfg(chaos_connect_plugin)]
            plugin::publish(index, slot.deployed);
            let finished = core::mem::take(&mut slot.finished);
            let _ = WATCH_STATES[index].try_update(Ordering::Release, Ordering::Relaxed, |old| {
                Some(view as u8 | (old & WATCH_BITS & !finished))
            });
        }
        #[cfg(chaos_target_generated)]
        if stopping && stopped {
            crate::agreement::stopped();
        }
        let states = core::array::from_fn(|index| slots[index].snapshot());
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
        crate::touch_palm::flush();
        #[cfg(chaos_connect_plugin)]
        {
            // Give an unannounced local request a full scan even under a
            // sustained stream of phone traffic. Never sleep with open files.
            if targeted_rounds < 8 {
                let waiting = (stopping && !stopped)
                    || (modules_allowed()
                        && slots.iter().any(|s| {
                            matches!(
                                s.pending,
                                Pending::Enable | Pending::Remove | Pending::Close
                            )
                        }));
                if NOTICES.wait(POLL_US, waiting, activity, delay) {
                    targeted_rounds += 1;
                    continue;
                }
            } else {
                delay(1_000);
                targeted_rounds = 0;
                continue;
            }
            targeted_rounds = 0;
        }
        #[cfg(not(chaos_connect_plugin))]
        delay(if stopping && !stopped {
            150_000
        } else {
            POLL_US
        });
        // Skip expensive filesystem scans only after startup and completed work.
        // Watch actions and lease release interrupt the wait at the normal tick.
        if catalog_published
            && published == Some(states)
            && slots
                .iter()
                .all(|s| matches!(s.pending, Pending::Idle) && !s.auto)
        {
            for _ in 1..5 {
                #[cfg(chaos_target_generated)]
                if crate::agreement::pending() {
                    break;
                }
                #[cfg(chaos_connect_plugin)]
                if NOTICES.posted() || !matches!(activity(), dispatch::Activity::Off) {
                    break;
                }
                if !cube_runtime::idle_backoff_requested()
                    || WATCH_STATES
                        .iter()
                        .any(|s| s.load(Ordering::Acquire) & WATCH_BITS != 0)
                {
                    break;
                }
                delay(POLL_US);
            }
        }
    }
}

fn publish_snapshot(
    stage: &[u8],
    path: &[u8],
    states: &[ModuleState; COUNT],
    token: Option<[u8; 16]>,
) -> bool {
    let Ok(fd) = create_stage(stage) else {
        return false;
    };
    let write = |body: &[u8]| unsafe { io::fs_write_all(fd, body) };
    let wrote = write(b"chaos-cube-status 1")
        && token.is_none_or(|value| write(b" ") && write(&value))
        && write(b"\n")
        && APPROVED_PACKAGES
            .iter()
            .zip(states)
            .all(|(package, state)| {
                let state = match state {
                    ModuleState::Disabled | ModuleState::Starting | ModuleState::Unavailable => {
                        b" disabled\n".as_slice()
                    }
                    ModuleState::Installed => b" inactive_with_files\n",
                    ModuleState::Working => b" working\n",
                    ModuleState::Active | ModuleState::StopFailed => b" active\n",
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
    let mut stop_requested = stop.as_ref().ok().copied().flatten();
    let pending = WATCH_STATES[index].load(Ordering::Acquire) & WATCH_BITS;
    if stop_requested.is_none() {
        // The watch UI never opens files. Its detail page sets one of these
        // bits and the worker performs the I/O it needs.
        if pending & WATCH_REMOVE != 0 {
            if slot.state() == ModuleState::Disabled {
                slot.finished |= WATCH_REMOVE;
            } else {
                stop_requested = Some(Request::WatchRemove);
            }
        } else if pending & WATCH_STOP != 0 {
            if slot.state() == ModuleState::Disabled {
                slot.finished |= WATCH_STOP;
            } else {
                stop_requested = Some(Request::WatchClose);
            }
        }
    }
    let start_requested = pending & WATCH_START != 0;
    let closing = stop_requested.is_some();
    let path = match slot.pending {
        Pending::Idle => None,
        Pending::Enable => Some(package.load_request),
        // Both stop flavours keep the request slot busy until the UI owner
        // reports the outcome; only the cleanup path removes deployment files.
        Pending::Close | Pending::Remove => Some(package.disable_request),
        Pending::Cleanup => {
            finish_cleanup(package, slot);
            return;
        }
        Pending::FinishLoad { status, keep } => {
            #[cfg(feature = "signed-updates")]
            if slot.update.as_deref().is_some_and(updates::Update::trying) {
                finish_load(package, slot, status, keep);
                return;
            }
            if let Some(request) = stop_requested {
                let pending = if matches!(request, Request::WatchClose) {
                    Pending::Close
                } else {
                    Pending::Remove
                };
                queue_ui(index, package, slot, pending, Action::Disable, request);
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
            let removing = matches!(slot.pending, Pending::Remove);
            slot.restart_required = matches!(outcome, Outcome::RestartRequired);
            slot.pending = Pending::Idle;
            if matches!(outcome, Outcome::Disabled) {
                slot.prepared_resources = false;
                slot.protects_resources = false;
                if removing {
                    finish_cleanup(package, slot);
                } else {
                    // A watch close keeps the verified deployment so the same
                    // module can be switched on again without a re-delivery.
                    finish_stop(package, slot, b"inactive\n");
                }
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
            // Automatic and watch activation own no .load file. A busy UI
            // may not have claimed the mailbox by the next worker poll.
            Pending::Enable => {
                closing
                    || matches!(slot.request, Request::Local | Request::Phone(_))
                        && request_state(path) == Some(false)
            }
            Pending::Remove => {
                matches!(slot.request, Request::Local | Request::Phone(_))
                    && matches!(stop, Ok(None))
            }
            _ => false,
        };
        if !cancel || !cube_runtime::cancel(index) {
            return;
        }
        if matches!(slot.pending, Pending::Enable) {
            finish_load(
                package,
                slot,
                (!closing).then_some(b"cancelled\n".as_slice()),
                false,
            );
            return;
        }
        slot.pending = Pending::Idle;
        publish_result(package, slot.request, b"cancelled\n");
    }
    if let Some(request) = stop_requested {
        // Only a watch close keeps the deployment; every other stop deletes it.
        let pending = if matches!(request, Request::WatchClose) {
            Pending::Close
        } else {
            Pending::Remove
        };
        queue_ui(index, package, slot, pending, Action::Disable, request);
        return;
    }
    // A cancelled removal can fall through here while the withdrawal pass
    // drains its mailbox. Never start a new transaction from that path.
    if !modules_allowed() {
        return;
    }
    process_inbox(package, slot);
    if !modules_allowed() {
        return;
    }
    if start_requested || slot.auto {
        // The switch only writes a bit. Enabling from the watch or from the
        // bundled default uses the same verified deployment path as delivery.
        if matches!(slot.pending, Pending::Idle) {
            if slot.auto && matches!(slot.state(), ModuleState::Active) {
                slot.auto = false;
            } else {
                let request = if start_requested {
                    Request::WatchStart
                } else {
                    Request::Automatic
                };
                slot.auto = false;
                start_enable(package, index, slot, request, driver_ready);
            }
        }
        return;
    }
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
    let result = deliver_archive(package, slot, fd);
    let status = match result {
        Ok(status) => status,
        Err(IntakeError::Io | IntakeError::Missing) => b"io_error\n",
        Err(IntakeError::Rejected) => b"unverified\n",
        #[cfg(feature = "signed-updates")]
        Err(IntakeError::Superseded) => b"superseded\n",
        #[cfg(feature = "signed-updates")]
        Err(IntakeError::HostTooOld) => b"host_too_old\n",
    };
    if publish_status(package.status_stage, package.status, status)
        && !matches!(result, Err(IntakeError::Io | IntakeError::Missing))
    {
        unlink_if_present(package.claimed);
    }
}

fn deliver_archive(package: &ApprovedPackage, slot: &mut WorkerSlot, fd: i32)
    -> Result<&'static [u8], IntakeError> {
    #[cfg(feature = "signed-updates")]
    let result = if let Some(update) = slot.update.as_deref_mut() {
        update.deliver(package, fd)
    } else {
        stage_package(package, fd).map(|()| b"verified\n".as_slice())
    };
    #[cfg(not(feature = "signed-updates"))]
    let result = stage_package(package, fd).map(|()| b"verified\n".as_slice());
    if result.is_ok()
        && package.detached()
        && !slot.protects_resources
        && !slot.restart_required
        && slot.enabled == Some(true)
    {
        slot.auto = true;
    }
    slot.deployed |= result.is_ok();
    result
}

fn process_load(
    package: &ApprovedPackage,
    index: usize,
    slot: &mut WorkerSlot,
    driver_ready: bool,
) {
    let Ok(Some(request)) = read_request(package.load_request) else {
        return;
    };
    start_enable(package, index, slot, request, driver_ready);
}

/// Verify a deployment and queue activation. A delivered request and a watch
/// switch share this path, so both pass the same archive, image and ABI checks.
fn start_enable(
    package: &ApprovedPackage,
    index: usize,
    slot: &mut WorkerSlot,
    request: Request,
    driver_ready: bool,
) {
    if !publish_result(package, request, b"checking\n") {
        return;
    }
    slot.request = request;
    let ready = if !driver_ready {
        Err(b"driver_unavailable\n".as_slice())
    } else {
        // A bundled package that is missing or stale is re-staged from the exact
        // archive this Core was approved with, through the same intake checks.
        verify_deployment(package, slot).or_else(|status| match status {
            b"delivery_required\n" => {
                stage_bundle(package, slot).and_then(|()| verify_deployment(package, slot))
            }
            _ => Err(status),
        })
    };
    match ready {
        Ok(resident) => {
            queue_ui(
                index,
                package,
                slot,
                Pending::Enable,
                Action::Enable(resident),
                request,
            );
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
    #[cfg(feature = "signed-updates")]
    if let Some(update) = slot.update.as_deref_mut() {
        return update.load(package, &mut slot.registration, &mut slot.deployed);
    }
    let verification = verify_file(package.published, &package.archive, None)
        .and_then(|()| verify_file(package.module_path, &package.module, None));
    if let Err(error) = verification {
        return Err(match error {
            IntakeError::Missing => {
                slot.deployed = false;
                b"delivery_required\n"
            }
            IntakeError::Io => b"io_error\n",
            // A deployment left by an earlier Core build keeps the published
            // path but no longer matches the approved digest. Nothing else
            // rewrites it, so report it as undelivered and let the next
            // delivery replace it instead of failing forever.
            _ => {
                slot.deployed = false;
                b"delivery_required\n"
            }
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
        {
            slot.registration = load_verified(package.module_path, package.load_name, package.id);
        }
        #[cfg(chaos_lvgl8)]
        {
            slot.registration = platform::native_modules::load_cube(
                package.module_path,
                package.id,
                package.module.size,
                &package.module.digest,
            );
        }
    }
    match slot.registration {
        Registration::Accepted(resident) => Ok(resident),
        Registration::Rejected => Err(b"registration_failed\n"),
        Registration::NotLoaded => Err(b"load_failed\n"),
    }
}

/// Deploy the installer's copy of an approved package. The archive, image and
/// target checks in `stage_package` are the ones delivery uses as well.
fn stage_bundle(package: &ApprovedPackage, slot: &mut WorkerSlot) -> Result<(), &'static [u8]> {
    let Some(path) = package.bundled else {
        return Err(b"delivery_required\n");
    };
    let fd = open(path(), READ);
    if fd < 0 {
        return Err(if missing_file(fd) {
            b"delivery_required\n"
        } else {
            b"io_error\n"
        });
    }
    match stage_package(package, fd) {
        Ok(()) => {
            slot.deployed = true;
            Ok(())
        }
        Err(IntakeError::Rejected) => Err(b"unverified\n"),
        Err(_) => Err(b"io_error\n"),
    }
}

fn finish_load(
    package: &ApprovedPackage,
    slot: &mut WorkerSlot,
    status: Option<&'static [u8]>,
    keep: bool,
) {
    slot.pending = Pending::FinishLoad { status, keep };
    #[cfg(feature = "signed-updates")]
    if let Some(update) = slot.update.as_deref_mut() {
        if update.trying() {
            let active = status == Some(b"active\n");
            if !update.finish(package, active) {
                return;
            }
            if !active {
                slot.deployed = update.has_live();
                // An accepted or rejected native registration cannot be unloaded.
                // Recover on the next boot if this trial already reached insmod.
                slot.restart_required |= !matches!(slot.registration, Registration::NotLoaded);
                slot.auto = !slot.restart_required && slot.deployed && slot.enabled == Some(true);
            }
        }
    }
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
        && (matches!(slot.request, Request::Automatic | Request::WatchStart)
            || unlink_if_present(package.load_request))
    {
        if matches!(slot.request, Request::WatchStart) {
            slot.finished |= WATCH_START;
        }
        if keep {
            // A successful start keeps the switch on across Core restarts.
            save_enabled(package, slot, true);
        }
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
    #[cfg(feature = "signed-updates")]
    if slot
        .update
        .as_deref_mut()
        .is_some_and(|update| !update.remove())
    {
        publish_result(package, slot.request, b"disabled_cleanup_pending\n");
        return;
    }
    if !remove_deployment(package) {
        publish_result(package, slot.request, b"disabled_cleanup_pending\n");
    } else if publish_result(package, slot.request, b"disabled\n")
        && acknowledge_stop(package, slot)
    {
        slot.deployed = false;
        // An explicit delete stays off; the installer copy is not re-applied
        // until the user switches it on again.
        slot.auto = false;
        save_enabled(package, slot, false);
        slot.pending = Pending::Idle;
    }
}

fn finish_stop(package: &ApprovedPackage, slot: &mut WorkerSlot, status: &'static [u8]) {
    slot.pending = Pending::FinishStop(status);
    if publish_result(package, slot.request, status) && acknowledge_stop(package, slot) {
        slot.watch_failed = matches!(slot.request, Request::WatchClose | Request::WatchRemove)
            && status == b"deactivation_failed\n";
        if status == b"inactive\n" {
            // The user closed the module: keep the deployment, start it off
            // after a restart.
            slot.auto = false;
            save_enabled(package, slot, false);
        }
        slot.pending = Pending::Idle;
    }
}

fn acknowledge_stop(package: &ApprovedPackage, slot: &mut WorkerSlot) -> bool {
    match slot.request {
        Request::WatchClose => {
            slot.finished |= WATCH_STOP;
            true
        }
        Request::WatchRemove => {
            slot.finished |= WATCH_REMOVE;
            true
        }
        Request::Automatic | Request::WatchStart | Request::Local | Request::Phone(_) => {
            unlink_if_present(package.disable_request)
        }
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
        return if missing_file(fd) {
            Ok(None)
        } else {
            Err(IntakeError::Io)
        };
    }
    let mut data = [0u8; 18];
    let mut total = 0;
    let result = loop {
        if total == data.len() {
            break Err(IntakeError::Rejected);
        }
        let remaining = &mut data[total..];
        let read =
            unsafe { platform::fs_read(fd, remaining.as_mut_ptr().cast(), remaining.len() as u32) };
        if read < 0 || read as usize > remaining.len() {
            break Err(IntakeError::Io);
        }
        if read == 0 {
            break match &data[..total] {
                b"" | b"1" | b"load" | b"stop" | b"load\n" | b"stop\n" | b"load\r\n"
                | b"stop\r\n" => Ok(Some(Request::Local)),
                [token @ .., b'\n']
                    if token.len() == 16
                        && token.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) =>
                {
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
    match request {
        Request::Automatic | Request::Local => {
            publish_status(package.load_result_stage, package.load_result, status)
        }
        Request::WatchStart | Request::WatchClose | Request::WatchRemove => true,
        Request::Phone(token) => {
            let mut reply = [0u8; 64];
            let end = 17 + status.len();
            reply[..16].copy_from_slice(&token);
            reply[16] = b' ';
            reply[17..end].copy_from_slice(status);
            publish_status(
                package.load_result_stage,
                package.load_result,
                &reply[..end],
            )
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
    if artifact.size == 0 {
        return Err(IntakeError::Rejected);
    }
    let mut digest = Sha256::new();
    // The signed intake worker has a 24 KiB stack. Keep the smaller
    // buffer on the 8 KiB worker used by other targets.
    #[cfg(feature = "signed-updates")]
    let mut bytes = [0u8; 2048];
    #[cfg(not(feature = "signed-updates"))]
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
        // Sleep only on the worker, never in a UI callback. Bound each
        // burst even if a filesystem supplies short reads.
        #[cfg(feature = "signed-updates")]
        if next / 32768 != received / 32768 && next < artifact.size {
            delay(1_000);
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
