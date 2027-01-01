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

const PREFIX: usize = if cfg!(chaos_n67) { 300 } else { 308 }; // the only pointer is the trailing names array
const NAME: usize = 80;
const MAX_NAMES: usize = 64;
const TAG: usize = 32;
const DIR: i32 = 0xc01;
const PROXY_BYTES: u32 = if cfg!(chaos_n67) { 0x68 } else if cfg!(chaos_p65) { 0x7c } else { 0x74 };
const MUTEX_OFFSET: u32 = if cfg!(chaos_n67) { 0x44 } else if cfg!(chaos_p65) { 0x58 } else { 0x4c };
const BUSY_OFFSET: u32 = if cfg!(chaos_p65) { 0x38 } else { 0x2c };
const ARRAY_START: u32 = PROXY_BYTES - 12;
const ARRAY_END: u32 = PROXY_BYTES - 8;
const ARRAY_CAP: u32 = PROXY_BYTES - 4;

fn manifest(row: &Row) -> Result<[u8; 32]> {
    let package = name(&row.entry.package);
    if !package_id(package) || row.entry.locked() || !row.signed {
        return Err(-13);
    }
    // Check both parents with O_NOFOLLOW as well as the leaf. Read a
    // fixed, installed manifest, not a path obtained from its contents.
    #[cfg(any(chaos_p65, chaos_n67))]
    let _quickapp = disk::File::open(b"/data/quickapp\0", DIR)?;
    #[cfg(any(chaos_p65, chaos_n67))]
    let _root = disk::File::open(b"/data/quickapp/app\0", DIR)?;
    #[cfg(not(any(chaos_p65, chaos_n67)))]
    let _root = disk::File::open(b"/data/app\0", DIR)?;
    let mut path = [0; 96];
    #[cfg(any(chaos_p65, chaos_n67))]
    let prefix = b"/data/quickapp/app/";
    #[cfg(not(any(chaos_p65, chaos_n67)))]
    let prefix = b"/data/app/";
    path[..prefix.len()].copy_from_slice(prefix);
    let end = prefix.len() + package.len();
    path[prefix.len()..end].copy_from_slice(package);
    path[end] = 0;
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
    if base & 3 != 0 || !ram(base, PROXY_BYTES) {
        return Err(-11);
    }
    Ok(base)
}

// Require the complete transient PM work area to be idle on the .190
// proxy. Its private task layout is not shared with later models.
unsafe fn busy(p: u32) -> bool {
    if cfg!(chaos_n67) {
        (8..MUTEX_OFFSET).step_by(4).any(|off| word(p, off) != 0)
    } else {
        ptr::read_volatile((p + BUSY_OFFSET) as *const u8) == 2
    }
}
struct Manager(u32);
impl Manager {
    unsafe fn acquire() -> Result<Self> {
        let p = proxy()?;
        // P67 exposes a nonblocking manager lock. P65 only exports pthread's
        // timed lock, so first prove that its recursive-owner fields are idle
        // and pass an already-expired absolute deadline to avoid UI blocking.
        #[cfg(not(any(chaos_p65, chaos_n67)))]
        let locked = {
            let lock: unsafe extern "C" fn(u32) -> i32 = transmute(S.quickapp_mutex_trylock);
            lock(p + MUTEX_OFFSET)
        };
        #[cfg(any(chaos_p65, chaos_n67))]
        let locked = {
            let mutex = p + MUTEX_OFFSET;
            if ptr::read_volatile((mutex + 4) as *const i16) != 1
                || ptr::read_volatile((mutex + 16) as *const u32) != u32::MAX
            {
                return Err(-16);
            }
            let lock: unsafe extern "C" fn(u32, *const i64) -> i32 =
                transmute(S.quickapp_mutex_timedlock);
            let expired_deadline = [0i64; 2];
            lock(mutex, expired_deadline.as_ptr())
        };
        if locked != 0 {
            return Err(-16);
        }
        let guard = Self(p);
        if proxy()? != p || busy(p) {
            return Err(-16);
        }
        Ok(guard)
    }
}
impl Drop for Manager {
    fn drop(&mut self) {
        unsafe {
            let unlock: unsafe extern "C" fn(u32) -> i32 = transmute(S.quickapp_mutex_unlock);
            unlock(self.0 + MUTEX_OFFSET);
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
    let n = u32_at(value, PREFIX - 4);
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
    if !ram(p, PREFIX as u32 + 4) || word(p, PREFIX as u32 - 4) as usize != (value.len() - PREFIX) / NAME {
        return Err(STALE);
    }
    let names = word(p, PREFIX as u32);
    if !ram(names, (value.len() - PREFIX) as u32) {
        return Err(STALE);
    }
    copy_text(p, &mut value[..128])?;
    copy_text(p + 128, &mut value[128..192])?;
    copy_text(p + 192, &mut value[192..256])?;
    // Skip the unused padding byte, including for third-party applications.
    for range in [256..295, 296..PREFIX] {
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
    let Ok(hash) = manifest(row) else {
        return Ok(None);
    };
    // Never dereference a borrowed installed record outside the PM mutex.
    // Only retain a scalar size across allocation. capture_value obtains a
    // fresh record and checks its identity and length again under the lock.
    let count = {
        let _guard = Manager::acquire()?;
        let Ok(info) = registry::installed(row) else {
            return Ok(None);
        };
        if !ram(info[8], PREFIX as u32 + 4) {
            return Ok(None);
        }
        word(info[8], PREFIX as u32 - 4) as usize
    };
    if !(1..=MAX_NAMES).contains(&count) {
        return Ok(None);
    }
    let mut receipt = Bytes::zeroed(TAG + PREFIX + count * NAME)?;
    let (tag, value) = receipt.split_at_mut(TAG);
    capture_value(row, value)?;
    if check(row, value).is_err() {
        return Ok(None);
    }
    tag.copy_from_slice(&cube_runtime::installation_tag(owner, &hash, value, None)?);
    Ok(Some(receipt))
}

// Keep the manager's native ownership model: records, names and (when
// necessary) the pointer array come from the same user heap as the stock
// scanner. No Rust allocation or borrowed receipt crosses this boundary.
unsafe fn append(
    manager: &Manager,
    row: &Row,
    record: &mut Bytes,
    names: &mut Bytes,
    slots: &mut Bytes,
) -> Result<(bool, u32)> {
    let p = manager.0;
    let start = word(p, ARRAY_START);
    let end = word(p, ARRAY_END);
    let cap = word(p, ARRAY_CAP);
    let size = end.checked_sub(start).ok_or(BAD)?;
    let capacity = cap.checked_sub(start).ok_or(BAD)?;
    if size > capacity
        || capacity > 256 * 4
        || size >= super::catalog::LIMIT as u32 * 4
        || (start | end | cap) & 3 != 0
        || (start == 0 && cap != 0)
        || (start != 0 && !ram(start, capacity.max(4)))
    {
        return Err(BAD);
    }
    // Recheck absence and the complete array immediately before publication.
    // Do not touch native records, even when another installer reused a name.
    for i in 0..size / 4 {
        let item = word(start, i * 4);
        if item & 3 != 0 || !ram(item, PREFIX as u32 + 4) {
            return Err(BAD);
        }
        let mut same = true;
        for (j, &expected) in row.entry.package.iter().enumerate() {
            if ptr::read_volatile((item as *const u8).add(j)) != expected {
                same = false;
                break;
            }
            if expected == 0 {
                break;
            }
        }
        if same {
            return Err(STALE);
        }
    }
    let np = names.as_mut_ptr() as u32;
    record[PREFIX..].copy_from_slice(&np.to_le_bytes());
    let rp = record.as_mut_ptr() as u32;
    let mut retired = 0;
    let next = if end == cap {
        if (slots.len() as u32) < size + 4 {
            return Err(-28);
        }
        if size != 0 {
            ptr::copy_nonoverlapping(start as *const u8, slots.as_mut_ptr(), size as usize);
        }
        retired = start;
        slots.as_mut_ptr() as u32
    } else {
        start
    };
    // The original package lookup also runs without the writer mutex.
    // This single-core target must not switch tasks between pointer stores.
    #[cfg(chaos_n67)]
    let (lock_addr, unlock_addr) = (S.terminal_sched_lock, S.terminal_sched_unlock);
    #[cfg(not(chaos_n67))]
    let (lock_addr, unlock_addr) = (S.nuttx_sched_lock, S.nuttx_sched_unlock);
    let lock: unsafe extern "C" fn() -> i32 = transmute(lock_addr);
    let unlock: unsafe extern "C" fn() -> i32 = transmute(unlock_addr);
    if lock() != 0 {
        return Err(-16);
    }
    let unchanged = word(p, ARRAY_START) == start
        && word(p, ARRAY_END) == end
        && word(p, ARRAY_CAP) == cap
        && !busy(p);
    if unchanged {
        ((next + size) as *mut u32).write_volatile(rp);
        if next != start {
            ((p + ARRAY_START) as *mut u32).write_volatile(next);
            ((p + ARRAY_CAP) as *mut u32).write_volatile(next + slots.len() as u32);
        }
        ((p + ARRAY_END) as *mut u32).write_volatile(next + size + 4);
    }
    unlock();
    if !unchanged {
        return Err(STALE);
    }
    Ok((next != start, retired))
}

#[inline(never)]
pub(super) unsafe fn resume(owner: u32, row: &Row, receipt: &[u8]) -> Result<()> {
    if receipt.len() < TAG + PREFIX || row.entry.locked() || !row.signed {
        return Err(-2);
    }
    let (tag, value) = receipt.split_at(TAG);
    check(row, value)?;
    let hash = manifest(row)?;
    cube_runtime::installation_tag(owner, &hash, value, Some(tag))?;
    let mut record = Bytes::zeroed(PREFIX + 4)?;
    let mut names = Bytes::zeroed(value.len() - PREFIX)?;
    let mut slots = Bytes::zeroed(super::catalog::LIMIT * 4)?;
    record[..PREFIX].copy_from_slice(&value[..PREFIX]);
    names.copy_from_slice(&value[PREFIX..]);
    let manager = Manager::acquire()?;
    let (replace, retired) = append(&manager, row, &mut record, &mut names, &mut slots)?;
    core::mem::forget(record);
    core::mem::forget(names);
    if replace {
        core::mem::forget(slots);
    }
    drop(manager);
    if retired != 0 {
        let free: unsafe extern "C" fn(u32) = transmute(S.user_free);
        free(retired);
    }
    // Re-resolve through the original PM, including the native fingerprint.
    registry::installed(row)?;
    Ok(())
}
