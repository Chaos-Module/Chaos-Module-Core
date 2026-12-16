// SPDX-License-Identifier: Apache-2.0
//! Five small, fixed-name files form one application snapshot. Before the
//! first replacement, publish a journal of old and new SHA-256 digests. Its
//! removal is the commit point. An interrupted writer is rolled back only if
//! every changed file still belongs to that transaction.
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
pub(super) const COUNT: usize = 5;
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
const PATHS: [Path; COUNT] = [
    file!("apps.json", "visible", MAX_JSON),
    file!("apps.json_hide", "hidden", MAX_JSON),
    file!("chaos/appmgr_keep.bin", "keep", KEEP_LEN),
    file!("chaos/appmgr_excl.bin", "exclude", EXCL_LEN),
    file!("chaos/appmgr_apply.cfg", "mode", 2),
];
const LOG: &[u8] = b"/data/chaos/apps.commit\0";
const TEMP: &[u8] = b"/data/chaos/apps.prepare\0";
const BODY: usize = 8 + 64 * COUNT;
const LEN: usize = BODY + 32;
const IO: i32 = -5;
const NEEDS_RECOVERY: i32 = -117;
fn read(i: usize) -> Result<Bytes> {
    disk::load(PATHS[i].live, PATHS[i].limit, i != 0)
}
pub(super) fn snapshot() -> Result<Files> {
    recover()?;
    Ok([read(0)?, read(1)?, read(2)?, read(3)?, read(4)?])
}
/// Inspection tolerates bad preference lengths and larger JSON without
/// relaxing snapshot(), recover() or commit() for mutable callers.
pub(super) fn listing() -> Result<(Files, bool)> {
    recover()?;
    let mut invalid = false;
    let mut preference = |i| match read(i) {
        Err(BAD) => {
            invalid = true;
            Bytes::zeroed(0)
        }
        other => other,
    };
    let files = [
        disk::load(PATHS[0].live, MAX_VIEW, false)?,
        disk::load(PATHS[1].live, MAX_VIEW, true)?,
        preference(2)?,
        preference(3)?,
        preference(4)?,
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
fn recover() -> Result<()> {
    let log: Bytes = disk::load(LOG, LEN, true)?;
    if log.is_empty() {
        return Ok(());
    }
    if log.len() != LEN
        || &log[..4] != b"AMJ1"
        || log[4] == 0
        || log[4] >> COUNT != 0
        || digest(&log[..BODY]) != log[BODY..]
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
    for (i, p) in PATHS.iter().enumerate().rev() {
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
    if input
        .iter()
        .zip(&PATHS)
        .any(|(file, path)| file.len() > path.limit)
    {
        return Err(-75);
    }
    disk::matches(LOG, &[])?;
    let mut log = [0u8; LEN];
    log[..4].copy_from_slice(b"AMJ1");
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
        log[pos..pos + 32].copy_from_slice(&digest(&input[i]));
        log[pos + 32..pos + 64].copy_from_slice(&digest(next));
    }
    let mask = log[4];
    if mask == 0 {
        return check(input);
    }
    let checksum = digest(&log[..BODY]);
    log[BODY..].copy_from_slice(&checksum);
    let prepare = (|| {
        for (i, p) in PATHS.iter().enumerate() {
            if mask & (1 << i) == 0 {
                continue;
            }
            if !input[i].is_empty() {
                disk::stage(p.backup, &input[i])?;
            }
            disk::stage(p.next, plan[i].as_deref().ok_or(BAD)?)?;
        }
        disk::stage(TEMP, &log)?;
        check(input)?;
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
        for (i, p) in PATHS.iter().enumerate() {
            if mask & (1 << i) != 0 {
                let next = plan[i].as_deref().ok_or(BAD)?;
                disk::matches(p.next, next)?;
                disk::matches(p.live, &input[i])?;
                replace(p.next, p.live)?;
            }
        }
        for (i, p) in PATHS.iter().enumerate() {
            disk::matches(p.live, plan[i].as_deref().unwrap_or(&input[i]))?;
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
