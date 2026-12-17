// SPDX-License-Identifier: Apache-2.0
//! Borrow the stock face catalogue on the UI thread. The caller receives
//! only copies. Neither manager nodes nor selector entries are writable here.
use super::{Result, BAD};
use crate::{
    generated_symbols::SYMBOLS as S,
    platform::p67_memory::{ram, word},
};
use core::ptr;

const LIMIT: usize = 64;
const ID: usize = 32;
const NAME: usize = 64;
const ENTRY: usize = ID + NAME;
pub(crate) const BYTES: usize = 8 + ENTRY * LIMIT;
type Key = [u8; ID];

fn valid(p: u32, bytes: u32) -> bool {
    p & 3 == 0 && ram(p, bytes)
}

unsafe fn byte(p: u32, offset: u32) -> u8 {
    ((p + offset) as *const u8).read_volatile()
}

unsafe fn text<const N: usize>(p: u32) -> Result<[u8; N]> {
    let mut out = [0; N];
    for i in 0..N {
        let b = ptr::read_volatile((p as *const u8).add(i));
        if b == 0 {
            let value = core::str::from_utf8(&out[..i]).map_err(|_| BAD)?;
            if value.chars().any(char::is_control) {
                return Err(BAD);
            }
            return Ok(out);
        }
        out[i] = b;
    }
    Err(BAD)
}

unsafe fn eligible(p: u32) -> Result<Option<Key>> {
    if !valid(p, 0x94) {
        return Err(BAD);
    }
    // Type 1 = downloaded. Current, deleted, system and AOD entries are
    // never selectable, even if their IDs were once saved by the caller.
    if byte(p, 0x88) != 1 || byte(p, 0x90) != 0 || byte(p, 0x91) != 0 {
        return Ok(None);
    }
    let id = text::<ID>(p + 8)?;
    if id[0] == 0 {
        return Err(BAD);
    }
    Ok(Some(id))
}

pub(crate) unsafe fn catalog(out: &mut [u8]) -> Result<i32> {
    if out.len() != BYTES {
        return Err(-22);
    }
    out.fill(0);
    let manager = word(S.face_manager_slot as u32, 0);
    if !valid(manager, 0x78) {
        return Err(-11);
    }
    let head = manager + 0x70;
    let mut prev = head;
    let mut count = 0usize;
    for _ in 0..=256 {
        let p = word(prev, 4);
        if p == head {
            if word(head, 0) != prev || word(S.face_manager_slot as u32, 0) != manager {
                return Err(BAD);
            }
            out[..4].copy_from_slice(&1u32.to_le_bytes());
            out[4..8].copy_from_slice(&(count as u32).to_le_bytes());
            return Ok(count as i32);
        }
        if !valid(p, 0x94) || word(p, 0) != prev {
            return Err(BAD);
        }
        prev = p;
        let Some(id) = eligible(p)? else {
            continue;
        };
        if count == LIMIT {
            return Err(-28);
        }
        let from = 8 + count * ENTRY;
        if out[8..from].chunks_exact(ENTRY).any(|e| e[..ID] == id) {
            return Err(BAD);
        }
        let name = text::<NAME>(p + 0x48).unwrap_or([0; NAME]);
        out[from..from + ID].copy_from_slice(&id);
        out[from + ID..from + ENTRY].copy_from_slice(&name);
        count += 1;
    }
    Err(BAD)
}
