// SPDX-License-Identifier: Apache-2.0
//! Six catalog files and an optional, host-selected local record. Before the
//! first replacement, publish a journal of old and new SHA-256 digests. Its
//! removal is the commit point. An interrupted writer is rolled back only if
//! every changed file still belongs to that transaction.
use sha2::{Digest, Sha256};
use super::{
    catalog::{MAX_JSON, MAX_VIEW},
    digest,
    prefs::{EXCL_LEN, KEEP_LEN},
    Result, BAD, STALE,
};
use crate::platform::{
    native_modules as fs,
    p67_storage::{self as disk, Buffer},
};
pub(super) type Bytes = Buffer<MAX_VIEW>;
pub(super) const COUNT: usize = 6;
// Never read another module's local record for ordinary inventory operations.
// Only the controlled writer includes this seventh participant.
const PARTICIPANTS: usize = COUNT + 1;
type Files = [Bytes; COUNT];
struct Path {
    live: &'static [u8],
    next: &'static [u8],
    backup: &'static [u8],
    limit: usize,
}
macro_rules! file {
    ($path:literal,$id:literal,$max:expr) => {
        Path {
            live: concat!("/data/", $path, "\0").as_bytes(),
            next: concat!("/data/chaos/apps-", $id, ".next\0").as_bytes(),
            backup: concat!("/data/chaos/apps-", $id, ".before\0").as_bytes(),
            limit: $max,
        }
    };
}
const PATHS: [Path; PARTICIPANTS] = [
    // P65 and N67 mount the package manager below /data/quickapp. The
    // transaction log and Chaos preferences remain under /data/chaos.
    #[cfg(any(chaos_p65, chaos_n67))]
    file!("quickapp/apps.json", "visible", MAX_JSON),
    #[cfg(any(chaos_p65, chaos_n67))]
    file!("quickapp/apps.json_hide", "hidden", MAX_JSON),
    #[cfg(not(any(chaos_p65, chaos_n67)))]
    file!("apps.json", "visible", MAX_JSON),
    #[cfg(not(any(chaos_p65, chaos_n67)))]
    file!("apps.json_hide", "hidden", MAX_JSON),
    file!("chaos/appmgr_keep.bin", "keep", KEEP_LEN),
    file!("chaos/appmgr_excl.bin", "exclude", EXCL_LEN),
    file!("chaos/appmgr_apply.cfg", "mode", 2),
    file!("chaos/appmgr_scope.bin", "scope", super::prefs::SCOPE_LEN),
    Path {
        live: super::EXTENSION_RECORD,
        next: b"/data/chaos/apps-record.next\0",
        backup: b"/data/chaos/apps-record.before\0",
        limit: 12288 + 32,
    },
];
const LOG: &[u8] = b"/data/chaos/apps.commit\0";
const TEMP: &[u8] = b"/data/chaos/apps.prepare\0";
const BODY: usize = 8 + 64 * PARTICIPANTS;
const LEN: usize = BODY + 32;
const IO: i32 = -5;
const NEEDS_RECOVERY: i32 = -117;
fn read(i: usize) -> Result<Bytes> {
    disk::load(PATHS[i].live, PATHS[i].limit, i != 0)
}
fn include(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u32).to_le_bytes());
    hash.update(bytes);
}

pub(super) fn revision(files: &Files) -> [u8; 32] {
    let mut hash = Sha256::new();
    for bytes in files {
        include(&mut hash, bytes);
    }
    hash.finalize().into()
}

/// A display-only verification can yield between chunks. Never retain an
/// open file across UI callbacks. Commands always take a fresh full snapshot.
pub(super) struct DisplayCheck {
    hash: Sha256,
    index: usize,
    offset: usize,
    length: usize,
}

impl DisplayCheck {
    pub(super) fn new() -> Self {
        Self { hash: Sha256::new(), index: 0, offset: 0, length: 0 }
    }

    // A live journal needs the normal verified listing and recovery path.
    // Do not perform a write transaction inside a display refresh slice.
    fn clean_journal() -> Result<()> {
        match disk::File::open(LOG, crate::platform::O_RDONLY) {
            Err(-2) => Ok(()),
            Err(e) => Err(e),
            Ok(_) => Err(STALE),
        }
    }

    /// None means more work remains. Bound both bytes and time between
    /// yields, even if the device clock goes away. A single VFS operation
    /// can still outlast the budget.
    pub(super) fn advance(&mut self, expected: &[u8; 32]) -> Result<Option<bool>> {
        let start = unsafe { crate::platform::motion_milliseconds() };
        let mut remaining = 16;
        let mut buffer = [0; 512];
        Self::clean_journal()?;
        while self.index < COUNT {
            let path = &PATHS[self.index];
            let file = match disk::File::open(path.live, crate::platform::O_RDONLY) {
                Err(-2) if self.index != 0 && self.offset == 0 => None,
                other => Some(other?),
            };
            if let Some(file) = file {
                let length = file.seek(0, 2)?;
                if length == 0 || length > path.limit { return Err(BAD); }
                if self.offset == 0 {
                    self.length = length;
                    self.hash.update((length as u32).to_le_bytes());
                } else if length != self.length {
                    return Err(STALE);
                }
                file.seek(self.offset, 0)?;
                while self.offset < length {
                    let n = buffer.len().min(length - self.offset);
                    file.read(&mut buffer[..n])?;
                    self.hash.update(&buffer[..n]);
                    self.offset += n;
                    remaining -= 1;
                    if self.offset < length && spent(start, remaining) { return Ok(None); }
                }
                file.eof()?;
            } else {
                include(&mut self.hash, &[]);
                remaining -= 1;
            }
            self.index += 1;
            self.offset = 0;
            if self.index < COUNT && spent(start, remaining) { return Ok(None); }
        }
        Self::clean_journal()?;
        let current: [u8; 32] = core::mem::take(&mut self.hash).finalize().into();
        Ok(Some(&current == expected))
    }
}

fn spent(start: Option<u32>, remaining: usize) -> bool {
    remaining == 0 || start.is_some_and(|s| unsafe {
        crate::platform::motion_milliseconds().is_some_and(|now| now.wrapping_sub(s) >= 2)
    })
}

pub(super) fn empty_catalog() -> bool {
    [0, 1, 5]
        .iter()
        .all(|&i| disk::matches(PATHS[i].live, &[]).is_ok())
}
pub(super) fn snapshot() -> Result<Files> {
    recover()?;
    Ok([read(0)?, read(1)?, read(2)?, read(3)?, read(4)?, read(5)?])
}
/// Inspection tolerates bad preference lengths and larger JSON without
/// relaxing snapshot(), recover() or commit() for mutable callers.
pub(super) fn listing() -> Result<(Files, u32)> {
    recover()?;
    let mut invalid = 0;
    let mut inspect = |i: usize, issue| {
        let result = if i < 2 {
            // The package manager can replace the catalog between seek,
            // read and EOF. Reopen once, never splice two partial reads.
            // Leave the transactional snapshot and recovery paths strict.
            let load = || disk::load(PATHS[i].live, MAX_VIEW, i != 0);
            match load() {
                Err(IO | STALE) => load(),
                Err(-2 | BAD) if i == 0 => load(),
                result => result,
            }
        } else {
            read(i)
        };
        match result {
            Err(e) if e == BAD || (e == -2 && i == 0) => {
                // Missing optional files already return an empty buffer. An
                // existing empty/oversize file must still block mutations.
                invalid |= issue;
                Bytes::zeroed(0)
            }
            other => other,
        }
    };
    let pref = super::snapshot::INVALID_PREFERENCES;
    let files = [
        inspect(0, super::catalog::INVALID_ACTIVE)?,
        inspect(1, super::catalog::INVALID_HIDDEN)?,
        inspect(2, pref)?,
        inspect(3, pref)?,
        inspect(4, pref)?,
        inspect(5, pref)?,
    ];
    Ok((files, invalid))
}
fn clean(mask: u8) {
    for (i, path) in PATHS.iter().enumerate() {
        if mask & (1 << i) != 0 {
            fs::unlink_if_present(path.next);
            fs::unlink_if_present(path.backup);
        }
    }
    fs::unlink_if_present(TEMP);
}
fn remove(name: &[u8]) -> Result<()> {
    if !fs::unlink_if_present(name) {
        return Err(IO);
    }
    disk::matches(name, &[])
}
fn replace(from: &[u8], to: &[u8]) -> Result<()> {
    if fs::rename_path(from, to) {
        Ok(())
    } else {
        Err(IO)
    }
}
pub(super) fn recover() -> Result<()> {
    let log: Bytes = disk::load(LOG, LEN, true)?;
    if log.is_empty() {
        return Ok(());
    }
    // AMJ1 can have been left behind by the previous five-file writer.
    let count = match log.get(..4) {
        Some(b"AMJ1") => 5,
        Some(b"AMJ2") => PARTICIPANTS,
        _ => return Err(BAD),
    };
    let body = 8 + 64 * count;
    if log.len() != body + 32
        || log[4] == 0
        || log[4] >> count != 0
        || log[5] & !log[4] != 0
        || digest(&log[..body]) != log[body..]
        || log[4] & (1 << COUNT) != 0 && super::EXTENSION_RECORD.len() < 2
    {
        return Err(BAD);
    }
    let mut restore = 0u8;
    for (i, p) in PATHS.iter().enumerate() {
        if log[4] & (1 << i) == 0 {
            continue;
        }
        let pos = 8 + 64 * i;
        let now = digest(&read(i)?);
        if now == log[pos..pos + 32] {
            continue;
        }
        if now != log[pos + 32..pos + 64] {
            return Err(NEEDS_RECOVERY);
        }
        if log[5] & (1 << i) != 0 {
            let old: Bytes = disk::load(p.backup, p.limit, false)?;
            if digest(&old) != log[pos..pos + 32] {
                return Err(NEEDS_RECOVERY);
            }
        } else if i == 0 || digest(&[]) != log[pos..pos + 32] {
            return Err(BAD);
        }
        restore |= 1 << i;
    }
    for slot in (0..PARTICIPANTS).rev() {
        let i = publication_index(slot, log[6] == 1);
        let p = &PATHS[i];
        if restore & (1 << i) == 0 {
            continue;
        }
        let pos = 8 + 64 * i;
        if digest(&read(i)?) != log[pos + 32..pos + 64] {
            return Err(NEEDS_RECOVERY);
        }
        if log[5] & (1 << i) == 0 {
            remove(p.live)?;
        } else {
            replace(p.backup, p.live)?;
        }
        if digest(&read(i)?) != log[pos..pos + 32] {
            return Err(NEEDS_RECOVERY);
        }
    }
    remove(LOG)?;
    clean(log[4]);
    Ok(())
}
pub(super) fn check(input: &Files) -> Result<()> {
    for (p, original) in PATHS.iter().zip(input) {
        disk::matches(p.live, original)?;
    }
    Ok(())
}
pub(super) fn commit(input: &Files, plan: &[Option<Bytes>; COUNT]) -> Result<()> {
    commit_with_record(input, plan, None)
}

pub(super) fn commit_with_record(
    files: &Files,
    changes: &[Option<Bytes>; COUNT],
    record: Option<(&[u8], &[u8])>,
) -> Result<()> {
    publish_catalog(files, changes, record, false)
}
fn publication_index(slot: usize, hidden_first: bool) -> usize {
    if hidden_first && slot < 2 { slot ^ 1 } else { slot }
}
pub(super) fn publish_catalog(
    files: &Files,
    changes: &[Option<Bytes>; COUNT],
    record: Option<(&[u8], &[u8])>,
    hidden_first: bool,
) -> Result<()> {
    if record.is_some() && super::EXTENSION_RECORD.len() < 2 {
        return Err(-13);
    }
    let input: [&[u8]; PARTICIPANTS] = core::array::from_fn(|i| {
        if i == COUNT {
            record.map_or(&[][..], |v| v.0)
        } else {
            &files[i]
        }
    });
    let plan: [Option<&[u8]>; PARTICIPANTS] = core::array::from_fn(|i| {
        if i == COUNT {
            record.map(|v| v.1)
        } else {
            changes[i].as_deref()
        }
    });
    let paths = &PATHS[..COUNT + usize::from(record.is_some())];
    let check_all = || {
        for (p, bytes) in paths.iter().zip(input) {
            if bytes.len() > p.limit {
                return Err(-75);
            }
            disk::matches(p.live, bytes)?;
        }
        Ok(())
    };
    disk::matches(LOG, &[])?;
    if input.iter().zip(paths).any(|(b, p)| b.len() > p.limit) {
        return Err(-75);
    }
    let mut log = [0u8; LEN];
    log[..4].copy_from_slice(b"AMJ2");
    for (i, change) in plan.iter().enumerate() {
        let Some(next) = change else {
            continue;
        };
        if next.is_empty() || next.len() > PATHS[i].limit {
            return Err(-75);
        }
        if input[i][..] == next[..] {
            continue;
        }
        log[4] |= 1 << i;
        if !input[i].is_empty() {
            log[5] |= 1 << i;
        }
        let pos = 8 + 64 * i;
        log[pos..pos + 32].copy_from_slice(&digest(input[i]));
        log[pos + 32..pos + 64].copy_from_slice(&digest(next));
    }
    let mask = log[4];
    if mask == 0 {
        return check_all();
    }
    // AMJ2 reserved byte, covered by the checksum. Undo in reverse order.
    log[6] = u8::from(hidden_first);
    let checksum = digest(&log[..BODY]);
    log[BODY..].copy_from_slice(&checksum);
    let prepare = (|| {
        for (i, p) in paths.iter().enumerate() {
            if mask & (1 << i) == 0 {
                continue;
            }
            if !input[i].is_empty() {
                disk::stage(p.backup, input[i])?;
            }
            disk::stage(p.next, plan[i].ok_or(BAD)?)?;
        }
        disk::stage(TEMP, &log)?;
        check_all()?;
        disk::matches(LOG, &[])?;
        replace(TEMP, LOG)
    })();
    if let Err(e) = prepare {
        if disk::matches(LOG, &[]).is_ok() {
            clean(mask);
        }
        return Err(e);
    }
    let publish = (|| {
        disk::matches(LOG, &log)?;
        for slot in 0..paths.len() {
            let i = publication_index(slot, hidden_first);
            let p = &paths[i];
            if mask & (1 << i) != 0 {
                let next = plan[i].ok_or(BAD)?;
                disk::matches(p.next, next)?;
                disk::matches(p.live, input[i])?;
                replace(p.next, p.live)?;
            }
        }
        for (i, p) in paths.iter().enumerate() {
            disk::matches(p.live, plan[i].unwrap_or(input[i]))?;
        }
        remove(LOG)
    })();
    match publish {
        Ok(()) => {
            clean(mask);
            Ok(())
        }
        Err(e) => {
            recover().map_err(|_| NEEDS_RECOVERY)?;
            Err(if e == STALE { STALE } else { IO })
        }
    }
}
