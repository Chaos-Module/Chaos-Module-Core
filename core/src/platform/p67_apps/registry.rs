// SPDX-License-Identifier: Apache-2.0
//! UI-task access to the v3 native registry and quick app proxy.
//! Borrowed pointers are never stored in the catalog or across a UI callback.
use super::{
    catalog::{Book, Entry, Package, Row, LOCKED, NATIVE},
    Result, BAD, STALE,
};
use crate::{
    generated_symbols::SYMBOLS as S,
    platform::{
        self,
        p67_memory::{half, ram, readable, word},
    },
};
use core::{mem::transmute, ptr};

const FIRST_QUICK_APP: u32 = if cfg!(chaos_n67) { 82 } else { 256 };
const HIDDEN_OFFSET: u32 = if cfg!(chaos_n67) { 56 } else { 60 };
const CONTEXT_BYTES: u32 = if cfg!(chaos_n67) { 0xa0 } else { 0xd0 };
const PENDING: u32 = if cfg!(chaos_n67) { 54 } else { 58 };

#[derive(Clone, Copy)]
struct Node {
    p: u32,
    id: u32,
}
fn data(p: u32, n: u32) -> bool {
    p & 3 == 0 && ram(p, n)
}
unsafe fn copy_name(p: u32) -> Option<Package> {
    if !readable(p, 44) {
        return None;
    }
    let mut text = [0; 44];
    for (i, c) in text.iter_mut().enumerate() {
        *c = ptr::read_volatile((p as *const u8).add(i));
        if *c == 0 {
            let s = core::str::from_utf8(&text[..i]).ok()?;
            return (!s.is_empty() && !s.chars().any(char::is_control)).then_some(text);
        }
    }
    None
}
unsafe fn walk(mut visit: impl FnMut(Node, u32)) -> Result<u32> {
    let head = word(S.theme_registry as u32, 0);
    if !data(head, 8) {
        return Err(-11);
    }
    let mut p = word(head, 4);
    let mut signature = head;
    for _ in 0..=256 {
        if p == head {
            return Ok(signature);
        }
        if !data(p, HIDDEN_OFFSET + 4) {
            return Err(BAD);
        }
        let id = half(p, 16);
        let key = word(p, 8);
        signature = signature.rotate_left(7).wrapping_add(p ^ key ^ id);
        visit(Node { p, id }, key);
        p = word(p, 4);
    }
    Err(BAD)
}
// Read-only fallback for a missing or unparseable active catalog. Require
// matching registry, lookup and quick-app context. A broken walk contributes
// nothing, even if the first few nodes appeared valid.
pub(super) unsafe fn supplement(book: &mut Book) {
    // Validate the bounded chain before using firmware lookups that walk it.
    if !valid_registry() || signature().is_err() { return; }
    let before = book.count;
    let result = walk(|node, key| {
        if book.count == super::catalog::LIMIT || !(FIRST_QUICK_APP..0xffff).contains(&node.id) {
            return;
        }
        let Some(pkg) = copy_name(key) else { return };
        if book.find(&pkg).is_none() && target(node.id) == Some(pkg) {
            book.append_registered(pkg, node.hidden());
        }
    });
    if result.is_err() {
        book.count = before;
    }
}

pub(super) unsafe fn signature() -> Result<u32> {
    // Skip string reads and allocation on the idle path. Include the hidden bit so
    // a firmware re-registration that reused the same node is also observed.
    let mut state = 0u32;
    let list = walk(|n, _| state = state.rotate_left(5) ^ u32::from(n.hidden()))?;
    Ok(list ^ state)
}
unsafe fn lookup(pkg: &Package) -> Result<Option<Node>> {
    let mut found = None;
    let mut duplicate = false;
    walk(|node, key| {
        if copy_name(key).as_ref() == Some(pkg) {
            duplicate |= found.replace(node).is_some();
        }
    })?;
    if duplicate {
        return Err(BAD);
    }
    if let Some(n) = found {
        if n.id == 0 || n.id == 65535 || platform::app_lookup(n.id) as u32 != n.p {
            return Err(STALE);
        }
    }
    Ok(found)
}
impl Node {
    unsafe fn hidden(self) -> bool {
        ptr::read_volatile((self.p + HIDDEN_OFFSET) as *const u8) & 1 != 0
    }
    unsafe fn set(self, hidden: bool, force: bool) {
        if self.hidden() == hidden && !force {
            return;
        }
        let flags = (self.p + HIDDEN_OFFSET) as *mut u8;
        let value = ptr::read_volatile(flags);
        ptr::write_volatile(flags, (value & !1) | u8::from(hidden));
        let remove: unsafe extern "C" fn(u32) = transmute(S.app_launcher_remove);
        remove(self.id);
        if !hidden {
            platform::app_launcher_add(self.id as u16);
        }
    }
}
unsafe fn proxy_ready() -> bool {
    let table = word(S.quickapp_proxy_slot as u32, 0);
    data(table, 4)
}
unsafe fn valid_registry() -> bool {
    let api = word(S.theme_registry as u32, 24);
    readable(api, 0x5c)
        && api & 3 == 0
        && [4, 12, 88].iter().all(|&off| {
            let p = word(api, off);
            p & 1 != 0 && readable(p & !1, 2)
        })
}
/// The installed proxy provides all borrowed fields, including the native
/// extra, name, version and fingerprint. Never synthesize a registration.
pub(super) unsafe fn installed(row: &Row) -> Result<[u32; 11]> {
    if !proxy_ready() || !valid_registry() {
        return Err(-11);
    }
    if !row.signed {
        return Err(-13);
    }
    let mut info = [0u32; 11];
    let get: unsafe extern "C" fn(*const u8, *mut u32) -> i32 = transmute(S.quickapp_info);
    if get(row.entry.package.as_ptr(), info.as_mut_ptr()) != 0 {
        return Err(-2);
    }
    if copy_name(info[0]) != Some(row.entry.package)
        || !readable(info[1], 1)
        || !readable(info[3], 1)
        || !readable(info[4], 20)
        || !data(info[8], 0x127)
        || info[8] != info[0]
        || info[4] != info[0] + 0x10c
    {
        return Err(STALE);
    }
    for (i, b) in row.fingerprint.iter().enumerate() {
        if ptr::read_volatile((info[4] as *const u8).add(i)) != *b {
            return Err(STALE);
        }
    }
    Ok(info)
}
unsafe fn context(row: &Row) -> Result<u32> {
    if !valid_registry() {
        return Err(-11);
    }
    let get: unsafe extern "C" fn(*const u8) -> u32 = transmute(S.quickapp_context);
    let ctx = get(row.entry.package.as_ptr());
    if !data(ctx, CONTEXT_BYTES) || copy_name(word(ctx, 4)) != Some(row.entry.package) {
        return Err(-2);
    }
    Ok(ctx)
}
unsafe fn restore(row: &Row) -> Result<Node> {
    let info = installed(row)?;
    let id = ptr::read_volatile(S.quickapp_next_id as *const u16);
    if matches!(id, 0 | 65535) || !platform::app_lookup(id.into()).is_null() {
        return Err(-16);
    }
    let add: unsafe extern "C" fn(u16, *const u32) -> i32 = transmute(S.quickapp_register);
    if add(id, info.as_ptr()) != 0 {
        return Err(-12);
    }
    let node = lookup(&row.entry.package)?.ok_or(-2)?;
    if node.id != u32::from(id) {
        return Err(STALE);
    }
    context(row)?;
    Ok(node)
}
pub(super) unsafe fn visibility(row: &Row, force: bool) -> Result<()> {
    if row.entry.locked() {
        return Err(-13);
    }
    let hidden = row.entry.hidden();
    let node = match lookup(&row.entry.package)? {
        Some(n) => n,
        None if hidden => return Ok(()),
        None => restore(row)?,
    };
    // Refuse same-named native records without the real quick-app extra.
    context(row)?;
    node.set(hidden, force && hidden);
    Ok(())
}
/// Only explicit admission or authenticated removal of the last protection
/// can request a missing registration. Existing owners are left untouched.
pub(super) unsafe fn resume(owner: u32, row: &Row, receipt: &[u8], hide: bool) -> Result<bool> {
    if row.entry.locked() {
        return Err(-13);
    }
    if lookup(&row.entry.package)?.is_some() {
        return Ok(false);
    }
    match installed(row) {
        Err(-2) => super::installed::resume(owner, row, receipt)?,
        Err(e) => return Err(e),
        Ok(_) => {}
    }
    let node = restore(row)?;
    if hide {
        node.set(true, true);
    }
    Ok(true)
}
pub(super) unsafe fn launch(row: &Row) -> Result<()> {
    installed(row)?;
    #[cfg(chaos_n67)]
    {
        let launch: unsafe extern "C" fn(*const u8, *const u8) = transmute(S.quickapp_launch);
        launch(row.entry.package.as_ptr(), row.fingerprint.as_ptr());
    }
    #[cfg(not(chaos_n67))]
    let launch: unsafe extern "C" fn(*const u8, *const u8) -> i32 = transmute(S.quickapp_launch);
    #[cfg(not(chaos_n67))]
    if launch(row.entry.package.as_ptr(), row.fingerprint.as_ptr()) != 0 {
        return Err(-2);
    }
    Ok(())
}
pub(super) unsafe fn can_uninstall(row: &Row) -> Result<()> {
    if row.entry.locked() {
        return Err(-13);
    }
    installed(row)?;
    lookup(&row.entry.package)?.ok_or(-2)?;
    let ctx = context(row)?;
    if ptr::read_volatile((ctx + PENDING) as *const u8) != 0 {
        return Err(-16);
    }
    Ok(())
}
pub(super) unsafe fn uninstall(row: &Row) -> Result<()> {
    can_uninstall(row)?;
    #[cfg(chaos_n67)]
    {
        let remove: unsafe extern "C" fn(*const u8) = transmute(S.quickapp_uninstall);
        remove(row.entry.package.as_ptr());
    }
    #[cfg(not(chaos_n67))]
    let remove: unsafe extern "C" fn(*const u8, *const u8) = transmute(S.quickapp_uninstall);
    #[cfg(not(chaos_n67))]
    remove(row.entry.package.as_ptr(), row.fingerprint.as_ptr());
    Ok(())
}
/// Verify the negative result returned by the stock proxy, as well as the
/// absence of a live launcher registration. An unavailable service is unknown.
pub(super) unsafe fn absent(package: &Package) -> bool {
    if !proxy_ready() || !valid_registry() || !matches!(lookup(package), Ok(None)) {
        return false;
    }
    let get: unsafe extern "C" fn(*const u8, *mut u32) -> i32 = transmute(S.quickapp_info);
    let mut info = [0u32; 11];
    get(package.as_ptr(), info.as_mut_ptr()) == -1
}

pub(super) unsafe fn system(book: &Book, offset: u32, entries: &mut [Entry]) -> Result<(u32, u32)> {
    let mut total = 0;
    let mut count = 0;
    walk(|node, key| {
        let Some(pkg) = copy_name(key) else {
            return;
        };
        if book.find(&pkg).is_some() {
            return;
        }
        if total >= offset && count < entries.len() {
            let e = &mut entries[count];
            *e = Entry::EMPTY;
            e.flags = NATIVE | LOCKED;
            e.name[..44].copy_from_slice(&pkg);
            let label = b"ID ";
            e.package[..3].copy_from_slice(label);
            let mut n = node.id;
            let mut end = 4;
            while n >= 10 {
                end += 1;
                n /= 10;
            }
            n = node.id;
            for i in (3..end).rev() {
                e.package[i] = b'0' + (n % 10) as u8;
                n /= 10;
            }
            count += 1;
        }
        total += 1;
    })?;
    Ok((count as u32, total))
}

/// Resolve only user quick apps. Never substitute a native app or pass
/// firmware-owned names across the Cube boundary.
pub(super) unsafe fn target(id: u32) -> Option<Package> {
    if !(FIRST_QUICK_APP..0xffff).contains(&id) || id == crate::app::app_id() as u32 {
        return None;
    }
    let node = platform::app_lookup(id) as u32;
    if !data(node, HIDDEN_OFFSET + 4) || half(node, 16) != id || !valid_registry() {
        return None;
    }
    #[cfg(chaos_n67)]
    if word(node,28)!=S.quickapp_entry as u32 { return None; }
    let pkg = copy_name(word(node, 8))?;
    if !super::catalog::package_id(super::catalog::name(&pkg)) {
        return None;
    }
    let get: unsafe extern "C" fn(*const u8) -> u32 = transmute(S.quickapp_context);
    let ctx = get(pkg.as_ptr());
    if !data(ctx, CONTEXT_BYTES) || copy_name(word(ctx, 4)) != Some(pkg) {
        return None;
    }
    Some(pkg)
}

pub(super) unsafe fn presented(pkg: &Package, id: u32) -> bool {
    if target(id).as_ref() != Some(pkg) {
        return false;
    }
    let get: unsafe extern "C" fn(*const u8) -> u32 = transmute(S.quickapp_context);
    let ctx = get(pkg.as_ptr());
    let page = if cfg!(chaos_n67) { 0x2c } else { 0x30 };
    data(ctx, CONTEXT_BYTES) && word(ctx, page) != 0 && ptr::read_volatile((ctx + PENDING + 1) as *const u8) == 3
}

/// Apply only a live launcher override. The caller records whether the bit
/// was set by this owner. A pre-existing hidden bit is never taken over.
pub(super) unsafe fn overlay(row: &Row, hide: bool, owned: bool) -> Result<bool> {
    if row.entry.locked() || row.entry.hidden() {
        return Ok(false);
    }
    let Some(node) = lookup(&row.entry.package)? else {
        // A cold boot omits deep-hidden apps. Nothing needs changing until
        // the registry signature changes or a new selection is submitted.
        return if hide { Ok(false) } else { Err(-11) };
    };
    context(row)?;
    if !owned && node.hidden() {
        return Ok(false);
    }
    if owned || hide {
        node.set(hide, false);
    }
    Ok(hide)
}
