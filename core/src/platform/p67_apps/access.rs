// SPDX-License-Identifier: Apache-2.0
//! A single, pre-approved Cube can supply a UI-thread routing policy. Only
//! validated quick-app names cross the boundary. No passwords or policy
//! choices are known to the routing adapter.
use super::{
    catalog::{Package, Row, LIMIT},
    registry,
    wear::Watch,
    Result, Snapshot,
};
use crate::{
    cube_pages, cube_runtime,
    platform::{self, p67_transitions as routes},
};
use core::{mem::transmute, ptr};

const APPS: u32 = 1;
const ABOUT: u32 = 2;
const FACES: u32 = 4;
const SCOPE: u32 = 8;
const ALTERNATE_ENTRY: u32 = 16;
const OBSERVERS: u32 = APPS | ABOUT | FACES;
const QUERY: u32 = 1;
const REQUEST: u32 = 2;
const OFF_BODY: u32 = 3;
const PRESENTED: u32 = 4;
const UNCONFIRMED: u32 = 5;
const ABOUT_OPEN: u32 = 6;
const SUSPEND: u32 = 7;
const FACE: u32 = 8;
const ROUTE_FAILED: u32 = 9;
const QUERY_SCOPE: u32 = 10;
const RESTORE_STATUS: u32 = 11;
type Listener = unsafe extern "C" fn(u32, *const u8) -> i32;
#[derive(Clone, Copy)]
struct Binding {
    owner: u32,
    index: usize,
    listener: Listener,
    flags: u32,
}
#[derive(Clone, Copy)]
struct Launch {
    pkg: Package,
    ttl: u8,
    admitted: bool,
}
static mut POLICY: Option<Binding> = None;
static mut WATCH: Option<Watch> = None;
static mut LAUNCH: Option<Launch> = None;
// A native launch already accepted just before an off-body event can
// surface after cancellation. Keep its identity only until the old deadline.
static mut REVOKED: Option<Launch> = None;
static mut PAGE: Option<u32> = None;
static mut DELIVERING: u32 = 0;
static mut BUSY: bool = false;
static mut QUERYING: bool = false;
static mut LAST: Option<u32> = None;
static mut DELAY: u8 = 0;
static mut NEED_SYNC: bool = false;
// Ownership of stock bits set by this host, not provider callbacks or handles.
// These bits can outlive a disabled provider until reactivation or reboot.
static mut HIDDEN: [Package; LIMIT] = [[0; 44]; LIMIT];
static mut PREVIOUS: u32 = 0;
// Cache only stock-protected identities. The synchronous navigation callback
// must not allocate, parse a JSON catalog or ask the Cube to handle them.
static mut EXEMPT: [Package; LIMIT] = [[0; 44]; LIMIT];
static mut EXEMPT_COUNT: usize = 0;
unsafe fn exempt(pkg: &Package) -> bool {
    (&*ptr::addr_of!(EXEMPT))[..EXEMPT_COUNT].contains(pkg)
}

unsafe fn current() -> Option<Binding> {
    let b = POLICY?;
    let (image, owner) = cube_runtime::active(b.index)?;
    (owner == b.owner && image.contains_callback(b.listener as usize)).then_some(b)
}
pub(crate) unsafe fn delivering(owner: u32) -> bool {
    owner != 0 && DELIVERING == owner
}
unsafe fn notify(kind: u32, package: Option<&[u8]>) -> i32 {
    if BUSY {
        return -16;
    }
    let Some(b) = current() else {
        return -13;
    };
    BUSY = true;
    if matches!(kind, PRESENTED | UNCONFIRMED) {
        DELIVERING = b.owner;
    }
    let r = (b.listener)(kind, package.map_or(ptr::null(), |k| k.as_ptr()));
    DELIVERING = 0;
    BUSY = false;
    r
}

pub(super) unsafe fn face_query(id: &[u8; 32]) -> bool {
    POLICY.is_some_and(|b| b.flags & FACES != 0) && notify(FACE, Some(id)) == 1
}

/// No write permit. A provider may invalidate page-local authorizations
/// even when the covered view has handed off to a numeric input provider.
pub(crate) unsafe fn suspend() -> bool {
    current().is_some() && notify(SUSPEND, None) > 0
}

pub(crate) unsafe fn bind(index: usize, owner: u32, listener: usize, flags: u32) -> Result<i32> {
    if flags & !(OBSERVERS | SCOPE | ALTERNATE_ENTRY) != 0
        || (flags & ALTERNATE_ENTRY != 0 && flags & ABOUT == 0)
        || !cube_runtime::valid_handler(owner, listener)
        || POLICY.is_some_and(|b| b.owner != owner || b.listener as usize != listener)
    {
        return Err(-13);
    }
    let previous = POLICY.map_or(0, |b| b.flags);
    if (flags | previous) & OBSERVERS != 0 {
        let rc = routes::observe_routes(flags & OBSERVERS != 0);
        if rc != 0 {
            return Err(rc);
        }
    }
    if previous & FACES != 0 && flags & FACES == 0 {
        super::faces::release();
    }
    POLICY = Some(Binding {
        owner,
        index,
        listener: transmute::<usize, Listener>(listener),
        flags,
    });
    if (previous | flags) & APPS != 0 {
        NEED_SYNC = true;
        DELAY = 0;
    }
    if flags & OBSERVERS == 0 {
        WATCH = None;
        REVOKED = None;
        PAGE = None;
    }
    if (previous | flags) & ALTERNATE_ENTRY != 0
        && !crate::app::suppress_entries(flags & ALTERNATE_ENTRY != 0)
    {
        // Keep route protection even if the stock About page is unavailable.
        return Ok(1);
    }
    Ok(0)
}
pub(crate) unsafe fn wear(owner: u32, begin: bool) -> Result<i32> {
    if !current().is_some_and(|b| b.owner == owner) {
        return Err(-13);
    }
    WATCH = None;
    if begin {
        WATCH = Some(Watch::begin()?);
        REVOKED = None;
    }
    Ok(0)
}

pub(crate) fn recover() -> Result<()> {
    super::journal::recover()
}

pub(crate) unsafe fn querying() -> bool {
    QUERYING
}

pub(super) unsafe fn snapshot() -> Result<Snapshot> {
    let Some(b) = current().filter(|b| b.flags & SCOPE != 0) else {
        return Snapshot::load();
    };
    Snapshot::load_verified(|row, receipt| {
        // capture rechecks the live PM under its mutex, the local manifest
        // and the installation key. A matching JSON name alone is insufficient.
        if super::installed::capture(b.owner, row)?.as_deref() == Some(receipt) {
            Ok(())
        } else {
            Err(super::STALE)
        }
    })
}

// During PRESENTED, the provider may need to commit its new remaining-use
// count and visibility atomically. Allow only this read-only nested query.
// Do not retain the caller's record buffer or accept an app path from a Cube.
unsafe fn requested(b: Binding, pkg: &Package) -> Result<bool> {
    if QUERYING {
        return Err(-16);
    }
    QUERYING = true;
    let result = (b.listener)(QUERY_SCOPE, pkg.as_ptr());
    QUERYING = false;
    match result {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(-13),
    }
}
pub(crate) unsafe fn commit(owner: u32, old: &[u8], new: &[u8]) -> Result<bool> {
    let b = current()
        .filter(|b| b.owner == owner && b.flags & SCOPE != 0)
        .ok_or(-13)?;
    if QUERYING || (*ptr::addr_of!(super::STATE)).removal.busy() {
        return Err(-16);
    }
    let mut s = match snapshot() {
        // A new watch can have no application catalog at all. Do not invent
        // one, or assume that a missing active file means no hidden records.
        Err(-2) if super::journal::empty_catalog() => return Ok(false),
        other => other?,
    };
    s.scope_with(|pkg| requested(b, pkg), Some((old, new)), &mut |row| {
        super::installed::capture(owner, row)
    })?;
    // The transaction is already durable. On a cold device use the previous
    // checked receipt once, before dropping this snapshot. A missing receipt
    // leaves restoration to the next stock scan after reboot.
    for row in s.book().entries() {
        if !row.scoped && !row.entry.hidden() && !s.receipt(row).is_empty() {
            let _ = registry::resume(owner, row, s.receipt(row), false);
        }
    }
    NEED_SYNC = true;
    DELAY = 0;
    Ok(true)
}

unsafe fn remember_hidden(pkg: &Package) -> Result<()> {
    let slots = &mut *ptr::addr_of_mut!(HIDDEN);
    if !slots.contains(pkg) {
        *slots.iter_mut().find(|p| p[0] == 0).ok_or(-28)? = *pkg;
    }
    Ok(())
}

pub(super) unsafe fn inventory_changed(row: &Row, released: bool) {
    // Only an explicit, committed removal of a manual hide transfers its
    // bit. The normal policy pass decides whether it is safe to show now.
    if released {
        let _ = remember_hidden(&row.entry.package);
    }
    NEED_SYNC = true;
    DELAY = 0;
}

unsafe fn overlay(
    row: &Row,
    receipt: &[u8],
    release: bool,
    unavailable: &mut Option<Package>,
) -> Result<()> {
    let pkg = &row.entry.package;
    let slots = &mut *ptr::addr_of_mut!(HIDDEN);
    let active = slots.iter().position(|p| p == pkg);
    let hide = !row.entry.locked()
        && if release {
            row.scoped
        } else {
            // On a provider error keep the last durable selection. A
            // damaged record must not take over unrelated launcher items.
            match notify(QUERY, Some(pkg)) {
                0 => false,
                1 => true,
                _ => row.scoped,
            }
        };
    if !release && row.scoped && !hide && !row.entry.hidden() {
        if let Err(e) = registry::resume(current().ok_or(-13)?.owner, row, receipt, false) {
            if matches!(e, -2 | -13 | -74 | -116) && unavailable.is_none() {
                *unavailable = Some(*pkg);
            }
            return Err(e);
        }
    }
    if active.is_none() && !hide {
        return Ok(());
    }
    let slot = active
        .or_else(|| slots.iter().position(|p| p[0] == 0))
        .ok_or(-28)?;
    let applied = registry::overlay(row, hide, active.is_some())?;
    slots[slot] = if applied { *pkg } else { [0; 44] };
    Ok(())
}
unsafe fn reconcile(release: bool) -> Result<()> {
    if (*ptr::addr_of!(super::STATE)).removal.busy() {
        return Err(-16);
    }
    let mut s = snapshot()?;
    if !release {
        if let Some(b) = current().filter(|b| b.flags & SCOPE != 0) {
            s.scope_with(|pkg| requested(b, pkg), None, &mut |row| {
                super::installed::capture(b.owner, row)
            })?;
        }
    }
    for p in &mut *ptr::addr_of_mut!(HIDDEN) {
        if p[0] != 0 && s.book().find(p).is_none() {
            *p = [0; 44];
        }
    }
    EXEMPT_COUNT = 0;
    if !release {
        for row in s.book().entries().iter().filter(|row| row.entry.locked()) {
            EXEMPT[EXEMPT_COUNT] = row.entry.package;
            EXEMPT_COUNT += 1;
        }
    }
    let mut error = Ok(());
    let mut unavailable = None;
    for row in s.book().entries() {
        if let Err(e) = overlay(row, s.receipt(row), release, &mut unavailable) {
            // Invalid or absent installation data cannot improve by polling.
            // Retry transient service errors and reconsider on the next change.
            if !matches!(e, -2 | -13 | -74 | -116) {
                error = Err(e);
            }
        }
    }
    if !release && (error.is_ok() || unavailable.is_some()) {
        if let Some(b) = current().filter(|b| b.flags & SCOPE != 0) {
            let package = unavailable.as_ref().map(|p| p.as_slice());
            if notify(RESTORE_STATUS, package) > 0 {
                cube_pages::refresh_owner(b.owner);
            }
        }
    }
    LAST = registry::signature().ok();
    error
}
pub(crate) unsafe fn release(owner: u32) {
    if !POLICY.is_some_and(|b| b.owner == owner) {
        return;
    }
    WATCH = None;
    PAGE = None;
    LAUNCH = None;
    REVOKED = None;
    EXEMPT_COUNT = 0;
    crate::app::suppress_entries(false);
    super::faces::release();
    cube_pages::provider_route::abandon(owner);
    if POLICY.is_some_and(|b| b.flags & APPS != 0)
        || (&*ptr::addr_of!(HIDDEN)).iter().any(|p| p[0] != 0)
    {
        let _ = reconcile(true);
    }
    let _ = routes::observe_routes(false);
    POLICY = None;
    LAST = None;
    DELAY = 0;
    NEED_SYNC = false;
    PREVIOUS = 0;
}
unsafe fn request(pkg: &Package) -> bool {
    if !current().is_some_and(|b| b.flags & APPS != 0) {
        return false;
    }
    if exempt(pkg) {
        return false;
    }
    let rc = notify(REQUEST, Some(pkg));
    if rc > 0 {
        PAGE = Some(rc as u32);
    }
    rc != 0
}

/// Do not retain the original caller's launch arguments. An authorized
/// request always re-resolves its catalog and initiates a fresh open.
pub(crate) unsafe fn intercept(id: u32) -> bool {
    if !cube_runtime::is_ui_owner() || !POLICY.is_some_and(|b| b.flags & APPS != 0) {
        return false;
    }
    let Some(pkg) = registry::target(id) else {
        return false;
    };
    if let Some(l) = (&mut *ptr::addr_of_mut!(LAUNCH)).as_mut() {
        if !l.admitted && l.pkg == pkg {
            l.admitted = true;
            return false;
        }
    }
    request(&pkg)
}
pub(super) unsafe fn launch(row: &Row, receipt: &[u8], reader: bool) -> Result<()> {
    if !reader {
        if !row.entry.locked() && request(&row.entry.package) {
            return Err(-13);
        }
        return registry::launch(row);
    }
    if matches!(LAUNCH, Some(_)) {
        return Err(-115);
    }
    if row.scoped {
        let owner = current().filter(|b| b.flags & SCOPE != 0).ok_or(-13)?.owner;
        let hide = row.entry.hidden() || notify(QUERY, Some(&row.entry.package)) != 0;
        if registry::resume(owner, row, receipt, hide)? && hide && !row.entry.hidden() {
            remember_hidden(&row.entry.package)?;
        }
    }
    if REVOKED.is_some_and(|l| l.pkg == row.entry.package) {
        REVOKED = None;
    }
    LAUNCH = Some(Launch {
        pkg: row.entry.package,
        ttl: 34,
        admitted: false,
    });
    if let Some(b) = current() {
        cube_pages::provider_route::handoff(b.owner);
    }
    if let Err(e) = registry::launch(row) {
        cube_pages::provider_route::rejected();
        LAUNCH = None;
        return Err(e);
    }
    Ok(())
}
unsafe fn revoke() {
    WATCH = None;
    PAGE = None;
    if let Some(l) = ptr::replace(ptr::addr_of_mut!(LAUNCH), None) {
        notify(UNCONFIRMED, Some(&l.pkg));
        REVOKED = Some(l);
    }
    notify(OFF_BODY, None);
    NEED_SYNC = true;
    DELAY = 0;
    // Leave a covered foreground quick app without terminating its process.
    let id = routes::current_ids() >> 16;
    if let Some(pkg) =
        registry::target(id).filter(|pkg| !exempt(pkg) && notify(QUERY, Some(pkg)) == 1)
    {
        if REVOKED.is_some_and(|l| l.pkg == pkg) {
            REVOKED = None;
        }
        platform::activity_page_back();
    }
}
pub(super) unsafe fn tick() {
    let Some(b) = current() else {
        return;
    };
    if !cube_pages::provider_route::tick() {
        notify(ROUTE_FAILED, None);
    }
    if (&*ptr::addr_of!(WATCH))
        .as_ref()
        .is_some_and(|w| !w.drain(false))
    {
        revoke();
        cube_pages::refresh_owner(b.owner);
    }
    if b.flags & FACES != 0 {
        super::faces::poll();
    }
    if b.flags & ABOUT != 0 || matches!(LAUNCH, Some(_)) || matches!(REVOKED, Some(_)) {
        let ids = routes::current_ids();
        if let Some(mut late) = REVOKED {
            late.ttl = late.ttl.saturating_sub(1);
            if registry::target(ids >> 16) == Some(late.pkg) {
                REVOKED = None;
                if !exempt(&late.pkg) && notify(QUERY, Some(&late.pkg)) == 1 {
                    platform::activity_page_back();
                }
            } else {
                REVOKED = (late.ttl > 0).then_some(late);
            }
        }
        if b.flags & ABOUT != 0
            && PREVIOUS == crate::platform::about::PAGE_ID
            && ids >> 16 == 0x33
        {
            let page = notify(ABOUT_OPEN, None);
            if page > 0 {
                PAGE = Some(page as u32);
            }
        }
        PREVIOUS = ids;
        if let Some(mut l) = LAUNCH {
            l.ttl -= 1;
            let ready = registry::presented(&l.pkg, ids >> 16);
            if ready || l.ttl == 0 {
                LAUNCH = None;
                notify(if ready { PRESENTED } else { UNCONFIRMED }, Some(&l.pkg));
                NEED_SYNC = true;
                DELAY = 0;
                cube_pages::refresh_owner(b.owner);
            } else {
                LAUNCH = Some(l);
            }
        }
    }
    if let Some(page) = ptr::replace(ptr::addr_of_mut!(PAGE), None) {
        if !cube_pages::provider_route::open(b.index, b.owner, page) {
            notify(ROUTE_FAILED, None);
        }
    }
    if b.flags & APPS == 0 && !NEED_SYNC {
        return;
    }
    if DELAY != 0 {
        DELAY -= 1;
        return;
    }
    DELAY = 19;
    if NEED_SYNC || LAST != registry::signature().ok() {
        NEED_SYNC = reconcile(b.flags & APPS == 0).is_err();
    }
}
