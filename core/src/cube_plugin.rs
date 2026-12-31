//! Narrow Connect view of the existing approved catalog and delivery worker.
use super::*;
use crate::connect::{
    plugin::{cubes, Output},
    Error,
};

// Track the worker's actual deployment flag. Starting, storage failures and
// pending lifecycle requests cannot be mapped to a deployment from UI state.
static DEPLOYED: [AtomicU8; COUNT] = [const { AtomicU8::new(0) }; COUNT];
static REVISION: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
pub(super) fn publish(index: usize, deployed: bool) {
    if DEPLOYED[index].swap(deployed as u8, Ordering::AcqRel) != deployed as u8 {
        REVISION.fetch_add(1, Ordering::Release);
    }
}
pub(crate) fn plugin_revision() -> u32 {
    REVISION
        .load(Ordering::Acquire)
        .wrapping_add(update_revision())
}
pub(crate) fn plugin_state(i: usize) -> Result<u8, Error> {
    let (_, state) = watch_module(i).ok_or(Error::NotFound)?;
    Ok(if update_waiting(i) {
        ModuleState::RestartRequired as u8
    } else {
        state as u8
    })
}
pub(crate) fn plugin_catalog(i: usize, out: &mut Output) -> Result<(), Error> {
    let p = APPROVED_PACKAGES.get(i).ok_or(Error::NotFound)?;
    out.byte(u8::from(p.detached() && cfg!(feature = "signed-updates")))?;
    out.byte(DEPLOYED[i].load(Ordering::Acquire))?;
    out.u32(p.archive.size as u32)?;
    out.bytes(&p.archive.digest)?;
    #[cfg(feature = "signed-updates")]
    if p.detached() {
        out.u32(UPDATE_POLICY.baseline)?;
        out.u32(cube_runtime::HOST_SIZE as u32)?;
    }
    out.text(p.id)?;
    out.text(p.name)?;
    out.text(p.version)?;
    out.text(&module_version(i).unwrap_or_default())
}
pub(crate) fn plugin_accept(
    i: usize,
    update: bool,
    len: u32,
    hash: &[u8; 32],
) -> Result<(), Error> {
    let p = APPROVED_PACKAGES.get(i).ok_or(Error::NotFound)?;
    if !(1..=4194304).contains(&len) {
        return Err(Error::TooLarge);
    }
    let state = watch_module(i).ok_or(Error::NotFound)?.1;
    if !modules_allowed()
        || update_waiting(i)
        || !matches!(
            state,
            ModuleState::Disabled | ModuleState::Installed | ModuleState::Active
        )
    {
        return Err(Error::Busy);
    }
    if update != (state != ModuleState::Disabled) {
        return Err(Error::Exists);
    }
    if p.detached() {
        if !cfg!(feature = "signed-updates") {
            return Err(Error::Unsupported);
        }
    } else if update {
        return Err(Error::Exists);
    } else if p.archive.size != len as usize || hash != &p.archive.digest {
        return Err(Error::Crc);
    }
    Ok(())
}
pub(super) fn process(index: usize, p: &ApprovedPackage, slot: &mut WorkerSlot) {
    cubes::run(index, |fd, update| {
        if !slot.storage_ready
            || update != slot.deployed
            || !matches!(slot.pending, Pending::Idle)
            || slot.restart_required
            || (update && !p.detached())
        {
            let _ = close(fd);
            return 8;
        }
        match deliver_archive(p, slot, fd) {
            Ok(b"verified\n") => 1,
            Ok(b"restart_required\n") => 2,
            Ok(_) => 9,
            Err(IntakeError::Rejected) => 10,
            #[cfg(feature = "signed-updates")]
            Err(IntakeError::Superseded) => 4,
            #[cfg(feature = "signed-updates")]
            Err(IntakeError::HostTooOld) => 12,
            Err(_) => 9,
        }
    });
}
