// SPDX-License-Identifier: Apache-2.0
//! P67 .043. Preserve only the native values of a verified installation.
//! Never persist pointers, page IDs, JS, callbacks or a module-supplied path.
use super::{
    catalog::{name, package_id, Row, MAX_JSON},
    digest,
    journal::Bytes,
    json::Value,
    registry, Result, BAD, STALE,
};
use crate::{
    cube_runtime,
    generated_symbols::SYMBOLS as S,
    platform::{
        p67_memory::{ram, word},
        p67_storage as disk,
    },
};
use core::{mem::transmute, ptr};

const PREFIX: usize = 308; // the only pointer is the trailing names array
const NAME: usize = 80;
const MAX_NAMES: usize = 64;
const TAG: usize = 32;
const DIR: i32 = 0xc01;

fn manifest(row: &Row) -> Result<[u8; 32]> {
    let package = name(&row.entry.package);
    if !package_id(package) || row.entry.locked() || !row.signed {
        return Err(-13);
    }
    // Check both parents with O_NOFOLLOW as well as the leaf. Read a
    // fixed, installed manifest, not a path obtained from its contents.
    let _root = disk::File::open(b"/data/app\0", DIR)?;
    let mut path = [0; 96];
    path[..10].copy_from_slice(b"/data/app/");
    let end = 10 + package.len();
    path[10..end].copy_from_slice(package);
    let _home = disk::File::open(&path[..=end], DIR)?;
    let suffix = b"/manifest.json\0";
    path[end..end + suffix.len()].copy_from_slice(suffix);
    let bytes = disk::load::<MAX_JSON>(&path[..end + suffix.len()], MAX_JSON, false)?;
    let mut found = false;
    Value::parse(&bytes)?.object(|key, value, _| {
        if key == b"package" {
            let mut id = [0; 44];
            if found || value.text(&mut id)? != package.len() || id != row.entry.package {
                return Err(STALE);
            }
            found = true;
        }
        Ok(())
    })?;
    if !found {
        return Err(STALE);
    }
    Ok(digest(&bytes))
}

unsafe fn proxy() -> Result<u32> {
    let base = word(S.quickapp_proxy_slot as u32, 0);
    if base & 3 != 0 || !ram(base, 0x74) {
        return Err(-11);
    }
    Ok(base)
}

struct Manager(u32);
impl Manager {
    unsafe fn acquire() -> Result<Self> {
        let p = proxy()?;
        let lock: unsafe extern "C" fn(u32) -> i32 = transmute(S.quickapp_mutex_trylock);
        // The PackageManager starts at proxy+16. Its mutex protects the
        // installed array. Never block the UI thread on a concurrent edit.
        if lock(p + 0x4c) != 0 {
            return Err(-16);
        }
        let guard = Self(p);
        if proxy()? != p || ptr::read_volatile((p + 0x2c) as *const u8) == 2 {
            return Err(-16);
        }
        Ok(guard)
    }
}
impl Drop for Manager {
    fn drop(&mut self) {
        unsafe {
            let unlock: unsafe extern "C" fn(u32) -> i32 = transmute(S.quickapp_mutex_unlock);
            unlock(self.0 + 0x4c);
        }
    }
}

fn u32_at(bytes: &[u8], at: usize) -> usize {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}
fn string(bytes: &[u8]) -> Result<&[u8]> {
    let text = name(bytes);
    if text.is_empty()
        || text.len() == bytes.len()
        || core::str::from_utf8(text)
            .map_err(|_| BAD)?
            .chars()
            .any(char::is_control)
    {
        return Err(BAD);
    }
    Ok(text)
}
fn check(row: &Row, value: &[u8]) -> Result<()> {
    if value.len() < PREFIX
        || !row.signed
        || row.entry.locked()
        || string(&value[..128])? != name(&row.entry.package)
        || value[268..288] != row.fingerprint
        || u32_at(value, 288) != 20
        || value[292..295].iter().any(|&v| v > 1)
    {
        return Err(STALE);
    }
    string(&value[128..192])?;
    string(&value[192..256])?;
    let n = u32_at(value, 304);
    if !(1..=MAX_NAMES).contains(&n) || value.len() != PREFIX + n * NAME {
        return Err(BAD);
    }
    for pair in value[PREFIX..].chunks_exact(NAME) {
        string(&pair[..16])?;
        string(&pair[16..])?;
    }
    Ok(())
}
unsafe fn copy_text(from: u32, dest: &mut [u8]) -> Result<()> {
    for (i, c) in dest.iter_mut().enumerate() {
        *c = ptr::read_volatile((from as *const u8).add(i));
        if *c == 0 {
            return Ok(());
        }
    }
    Err(BAD)
}
unsafe fn capture_value(row: &Row, value: &mut [u8]) -> Result<()> {
    let _guard = Manager::acquire()?;
    let p = registry::installed(row)?[8];
    if !ram(p, 312) || word(p, 304) as usize != (value.len() - PREFIX) / NAME {
        return Err(STALE);
    }
    let names = word(p, 308);
    if !ram(names, (value.len() - PREFIX) as u32) {
        return Err(STALE);
    }
    copy_text(p, &mut value[..128])?;
    copy_text(p + 128, &mut value[128..192])?;
    copy_text(p + 192, &mut value[192..256])?;
    // Skip the unused padding byte, including for third-party applications.
    for range in [256..295, 296..308] {
        for i in range {
            value[i] = ptr::read_volatile((p as *const u8).add(i));
        }
    }
    for (i, pair) in value[PREFIX..].chunks_exact_mut(NAME).enumerate() {
        let from = names + (i * NAME) as u32;
        copy_text(from, &mut pair[..16])?;
        copy_text(from + 16, &mut pair[16..])?;
    }
    Ok(())
}

/// Missing stock metadata does not block hiding. It is never sufficient
/// evidence to reconstruct an installation after a cold start.
pub(super) unsafe fn capture(owner: u32, row: &Row) -> Result<Option<Bytes>> {
    let Ok(info) = registry::installed(row) else {
        return Ok(None);
    };
    if !ram(info[8], 312) {
        return Ok(None);
    }
    let count = word(info[8], 304) as usize;
    if !(1..=MAX_NAMES).contains(&count) {
        return Ok(None);
    }
    let Ok(hash) = manifest(row) else {
        return Ok(None);
    };
    let mut receipt = Bytes::zeroed(TAG + PREFIX + count * NAME)?;
    let (tag, value) = receipt.split_at_mut(TAG);
    capture_value(row, value)?;
    if check(row, value).is_err() {
        return Ok(None);
    }
    tag.copy_from_slice(&cube_runtime::installation_tag(owner, &hash, value, None)?);
    Ok(Some(receipt))
}
