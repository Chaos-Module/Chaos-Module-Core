// SPDX-License-Identifier: Apache-2.0
//! Authenticated, length-bounded records in the approved owner's directory.
use super::*;
use crate::{cube_intake, local_record as record};
use platform::{native_modules as fs, p67_storage as disk};
use zeroize::{Zeroize, Zeroizing};

const READ: u32 = 1;
const WRITE: u32 = 2;
const RANDOM: u32 = 3;
const DERIVE: u32 = 4;
const TAG: u32 = 5;
const TICKS: u32 = 6;
const BIND: u32 = 7;
const WEAR_BEGIN: u32 = 8;
const WEAR_END: u32 = 9;
const FACES: u32 = 10;
const WRITE_SCOPED: u32 = 11;
type Result<T> = core::result::Result<T, i32>;
static mut ELAPSED: u32 = 0;
pub(super) unsafe fn tick() {
    ELAPSED = ELAPSED.wrapping_add(UI_POLL_MS);
}

fn random(bytes: &mut [u8]) -> Result<()> {
    bytes.zeroize();
    disk::File::open(b"/dev/urandom\0", platform::O_RDONLY)?.read(bytes)?;
    if bytes.iter().all(|&b| b == bytes[0]) {
        bytes.zeroize();
        return Err(-5);
    }
    Ok(())
}

// config_path returns fixed-capacity storage. The checked filesystem API
// accepts one C string, including exactly one trailing terminator.
fn filename(buf: &[u8; 160]) -> Result<&[u8]> {
    core::ffi::CStr::from_bytes_until_nul(buf)
        .map(|s| s.to_bytes_with_nul())
        .map_err(|_| -22)
}

fn replace(path: &[u8], stage: &[u8], bytes: &[u8]) -> Result<()> {
    disk::stage(stage, bytes)?;
    if !fs::rename_path(stage, path) {
        return Err(-5);
    }
    disk::matches(path, bytes)
}

unsafe fn key(owner: u32, create: bool) -> Result<Zeroizing<[u8; 32]>> {
    let path_buf = config_path(owner, b"/local.key").ok_or(-13)?;
    let path = filename(&path_buf)?;
    let mut key = Zeroizing::new([0; 32]);
    match disk::File::open(path, platform::O_RDONLY) {
        Ok(file) => {
            if file.seek(0, 2)? != 32 {
                return Err(-74);
            }
            file.seek(0, 0)?;
            file.read(&mut *key)?;
        }
        Err(-2) if create => {
            let stage_buf = config_path(owner, b"/local-key.new").ok_or(-13)?;
            let stage = filename(&stage_buf)?;
            random(&mut *key)?;
            replace(path, stage, &*key)?;
        }
        Err(-2) => return Err(-117),
        Err(e) => return Err(e),
    }
    Ok(key)
}

pub(crate) unsafe fn installation_tag(
    owner: u32,
    manifest: &[u8; 32],
    identity: &[u8],
    expected: Option<&[u8]>,
) -> Result<[u8; 32]> {
    let index = owner_index(owner).ok_or(-13)?;
    if Some(index) != cube_intake::extension_slot() || cube_intake::service_role(index) != 4 {
        return Err(-13);
    }
    record::installation(&*key(owner, false)?, manifest, identity, expected)
}

unsafe fn persist(owner: u32, index: usize, op: u32, buf: &mut [u8]) -> Result<i32> {
    use platform::p67_apps::access;
    access::recover()?;
    let path_buf = config_path(owner, b"/local.bin").ok_or(-13)?;
    let path = filename(&path_buf)?;
    let old = match disk::load::<{ record::SEALED }>(path, record::SEALED, false) {
        Ok(bytes) => Some(bytes),
        Err(-2) if op == WRITE || op == WRITE_SCOPED => None,
        Err(e) => return Err(e),
    };
    if op != READ && !cube_intake::prepare_configuration_directory(index) {
        return Err(-5);
    }
    let secret = key(owner, old.is_none())?;
    if let Some(raw) = old.as_ref() {
        let payload = record::authenticated(&secret, raw)?;
        if op == READ {
            if payload.len() > buf.len() {
                return Err(-28);
            }
            buf[..payload.len()].copy_from_slice(payload);
            return Ok(payload.len() as i32);
        }
    }
    let next_buf = config_path(owner, b"/local.new").ok_or(-13)?;
    let next = filename(&next_buf)?;
    let mut bytes = disk::Buffer::<{ record::SEALED }>::zeroed(buf.len() + record::TAG)?;
    bytes[..record::TAG].copy_from_slice(&record::seal(&secret, buf));
    bytes[record::TAG..].copy_from_slice(buf);
    if op == WRITE_SCOPED {
        if path != cube_intake::EXTENSION_RECORD {
            return Err(-13);
        }
        if access::commit(owner, old.as_deref().unwrap_or_default(), &bytes)? {
            return Ok(0);
        }
    }
    disk::stage(next, &bytes)?;
    disk::matches(path, old.as_deref().unwrap_or_default())?;
    if !fs::rename_path(next, path) {
        return Err(-5);
    }
    disk::matches(path, &bytes)?;
    Ok(0)
}

unsafe fn execute(owner: u32, op: u32, data: *mut u8, n: usize) -> Result<i32> {
    let index = owner_index(owner).ok_or(-13)?;
    if Some(index) != cube_intake::extension_slot() || cube_intake::service_role(index) != 4 {
        return Err(-13);
    }
    let starting = starting(owner);
    let image = if starting {
        ACTIVATING_IMAGE
    } else {
        active(index).filter(|(_, id)| *id == owner).map(|p| p.0)
    }
    .ok_or(-13)?;
    use platform::p67_apps::access;
    if access::querying() {
        return Err(-16);
    }
    let read = op == READ || op == TICKS;
    let allowed = (read && (starting || cube_pages::callback_owner(owner)))
        || (op == FACES && cube_pages::callback_owner(owner))
        || (op == BIND && starting)
        || (matches!(op, WRITE | WRITE_SCOPED | READ | TICKS) && access::delivering(owner))
        || cube_pages::event_owner(owner);
    if !allowed {
        return Err(-13);
    }
    if matches!(op, WEAR_BEGIN | WEAR_END) {
        if n != 0 || !data.is_null() {
            return Err(-22);
        }
        return access::wear(owner, op == WEAR_BEGIN);
    }
    if !(1..=record::LIMIT).contains(&n) || !image.contains_writable(data as usize, n) {
        return Err(-22);
    }
    let buf = core::slice::from_raw_parts_mut(data, n);
    match op {
        READ | WRITE | WRITE_SCOPED => return persist(owner, index, op, buf),
        FACES => return platform::p67_apps::faces::catalog(buf),
        BIND if n == 8 => {
            let handler = u32::from_le_bytes(buf[..4].try_into().unwrap()) as usize;
            let flags = u32::from_le_bytes(buf[4..].try_into().unwrap());
            return access::bind(index, owner, handler, flags);
        }
        RANDOM if n == 16 => random(buf)?,
        DERIVE if n == 38 => {
            let (digits, out) = buf.split_at_mut(6);
            let secret = key(owner, false);
            let result = secret.and_then(|key| record::derive(&key, digits, out));
            digits.zeroize();
            if let Err(e) = result {
                out.zeroize();
                return Err(e);
            }
        }
        TAG if n == 80 => {
            let (parts, out) = buf.split_at_mut(48);
            let (key, nonce) = parts.split_at(32);
            out.copy_from_slice(&record::verifier(
                key.try_into().unwrap(),
                nonce.try_into().unwrap(),
            ));
        }
        TICKS if n == 4 => buf.copy_from_slice(&ELAPSED.to_le_bytes()),
        _ => return Err(-22),
    }
    Ok(0)
}

pub(super) unsafe extern "C" fn command(owner: u32, op: u32, data: *mut u8, size: u32) -> i32 {
    execute(owner, op, data, size as usize).unwrap_or_else(|e| e)
}
