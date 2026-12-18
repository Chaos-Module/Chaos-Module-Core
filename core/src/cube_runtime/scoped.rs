// SPDX-License-Identifier: Apache-2.0
use super::*;
use chaos_sdk::{DirectoryEntry, ENTRY_DIRECTORY, ENTRY_FILE};
use platform::directory;

#[repr(C)]
pub(super) struct Request {
    offset: u32,
    bytes: u32,
    path: [u8; 250],
    entry: DirectoryEntry,
}
const _: () = assert!(mem::size_of::<Request>() == 356);

pub(super) unsafe extern "C" fn call(owner: u32, op: u32, req: *mut Request) -> i32 {
    let Some(index) = owner_index(owner) else { return -13 };
    if crate::cube_intake::service_role(index) != 8 || !cube_pages::callback_owner(owner) {
        return -13;
    }
    let Some((image, _)) = active(index) else { return -13 };
    if !req.is_aligned() || !image.contains_writable(req as usize, mem::size_of::<Request>()) {
        return -22;
    }
    let r = &mut *req;
    if op == 4 { return cube_pages::deferred::session(); }
    if op == 3 { return cube_pages::deferred::queue(owner, r.offset); }
    if op == 5 { return cube_pages::scoped_confirm::prompt(owner, r.offset, r.bytes, &r.path); }
    if !cube_pages::event_owner(owner) { return -13; }
    if op == 6 {
        return if cube_pages::scoped_confirm::consume(owner, r.offset) { 0 } else { -13 };
    }
    run(op, r).unwrap_or_else(|e| e)
}

fn run(op: u32, r: &mut Request) -> Result<i32, i32> {
    let n = r.path.iter().position(|&c| c == 0).ok_or(-22)?;
    let path = &r.path[..n];
    if r.offset > 400 || !chaos_sdk::valid_data_relative_path(path)
        || !directory::in_service_scope(path) { return Err(-13); }
    let mut row = DirectoryEntry::EMPTY;
    let Some(size) = directory::scoped_next(path, r.offset, &mut row)? else {
        return if op == 1 { Ok(0) } else { Err(-116) };
    };
    if op == 1 {
        r.bytes = size;
        r.entry = row;
        return Ok(1);
    }
    if op != 2 || !matches!(row.kind, ENTRY_DIRECTORY | ENTRY_FILE)
        || row.kind != r.entry.kind || size != r.bytes || row.name_bytes() != r.entry.name_bytes() {
        return Err(-116);
    }
    let name = row.name_bytes().ok_or(-22)?;
    let end = n + 1 + name.len();
    if end >= r.path.len() { return Err(-36); }
    let mut target = r.path;
    target[n] = b'/';
    target[n+1..end].copy_from_slice(name);
    Ok(directory::remove_cube_entry(&target[..end], row.kind))
}
