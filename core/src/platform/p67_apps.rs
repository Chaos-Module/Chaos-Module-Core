// SPDX-License-Identifier: Apache-2.0
//! Local application catalog for the verified v3 adapters. The public tail borrows an owned
//! writable catalog for one UI callback. Never trust module-supplied metadata.
#[cfg(not(chaos_n67))]
pub(crate) mod access;
mod catalog;
#[cfg(not(chaos_n67))]
pub(crate) mod faces;
#[cfg(not(chaos_n67))]
mod installed;
mod journal;
mod json;
mod prefs;
mod preview;
mod registry;
mod removal;
mod size;
mod snapshot;
#[cfg(not(chaos_n67))]
mod wear;

use crate::{cube_intake, cube_pages, cube_runtime};
use catalog::{name, Entry, EXCLUDED, HIDDEN, LIMIT, RESTART};
use core::{mem, ptr};
use cube_intake::EXTENSION_RECORD;
use preview::Preview;
use sha2::{Digest, Sha256};
use snapshot::{bit, Snapshot};
type Result<T> = core::result::Result<T, i32>;
const BAD: i32 = -74;
const STALE: i32 = -116;
const READONLY: u32 = 1;
const INCOMPLETE: u32 = 2;
const ROLE: u8 = 6;
const LIST: u32 = 1;
const SIZE: u32 = 2;
const OPEN: u32 = 3;
const HIDE: u32 = 4;
const SHOW: u32 = 5;
const EXCLUDE: u32 = 6;
const INCLUDE: u32 = 7;
const DEEP: u32 = 8;
const NORMAL: u32 = 9;
const REAPPLY: u32 = 10;
const CONFIRM: u32 = 11;
const UNINSTALL: u32 = 12;
const SYSTEM: u32 = 13;
const ATTACH: u32 = 14;
const DETACH: u32 = 15;

#[repr(C)]
pub(crate) struct Catalog {
    version: u32,
    count: u32,
    deep: u32,
    status: u32,
    revision: [u8; 32],
    selected: [u32; 2],
    succeeded: [u32; 2],
    failed: [u32; 2],
    offset: u32,
    total: u32,
    entries: [Entry; LIMIT],
}
const _: () = {
    assert!(mem::size_of::<Catalog>() == 9552);
    assert!(mem::size_of::<Entry>() == 148);
    assert!(mem::offset_of!(Catalog, entries) == 80);
};
impl Catalog {
    fn mask(&self) -> u64 {
        self.selected[0] as u64 | ((self.selected[1] as u64) << 32)
    }
    fn set(&mut self, i: usize, ok: bool) {
        let flags = if ok {
            &mut self.succeeded
        } else {
            &mut self.failed
        };
        flags[i / 32] |= 1 << (i % 32);
    }
    fn accepted(&self) -> i32 {
        (self.succeeded[0].count_ones() + self.succeeded[1].count_ones()) as i32
    }
}
fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

struct State {
    owner: u32,
    delay: u8,
    last: Option<u32>,
    scan: Option<size::Scan>,
    preview: Option<Preview>,
    recheck: Option<(u32, journal::DisplayCheck)>,
    detail: bool,
    size_redraw: bool,
    watching: bool,
    retries: u8,
    suspended: bool,
    removal: removal::Removal,
}
impl State {
    const EMPTY: Self = Self {
        owner: 0,
        delay: 0,
        last: None,
        scan: None,
        preview: None,
        recheck: None,
        detail: false,
        size_redraw: false,
        watching: true,
        retries: 0,
        suspended: false,
        removal: removal::Removal::EMPTY,
    };
}
static mut STATE: State = State::EMPTY;
// Only the manager's LIST and same-render SIZE can see these rows.
// Actions, confirmations, system lists and extension readers always reload.
static mut RENDER_LIST: Option<(u32, Snapshot)> = None;
pub(crate) unsafe fn finish_render() {
    let Some((owner, list)) = (*ptr::addr_of_mut!(RENDER_LIST)).take() else { return; };
    let state = &mut *ptr::addr_of_mut!(STATE);
    if owner == state.owner && list.issues == 0 && !state.removal.busy() {
        state.preview = match state.recheck.as_ref() {
            // A cancelled or reversed slide does not renew an unverified preview.
            Some((at, _)) => Some(Preview::from_display(list, *at)),
            None => Preview::capture(list),
        };
    }
}
// A separately approved reader owns only its incremental size scan. It can
// never attach as the manager, consume uninstall permits or change preferences.
static mut READER: State = State::EMPTY;
pub(crate) unsafe fn release_reader(owner: u32) {
    #[cfg(not(chaos_n67))]
    access::release(owner);
    if READER.owner == owner {
        READER = State::EMPTY;
    }
}
unsafe fn read(state: &mut State, s: &Snapshot, c: &mut Catalog, system: bool) -> Result<i32> {
    state.detail = false;
    c.version = 1;
    c.deep = s.deep as u32;
    c.revision = s.revision;
    c.selected = [0; 2];
    if s.issues != 0 {
        c.status |= READONLY | s.issues;
    } else if state.suspended {
        state.suspended = false;
        state.watching = true;
        state.last = None;
        state.delay = 0;
    }
    if system {
        let (count, total) = registry::system(s.book(), c.offset, &mut c.entries)?;
        c.count = count;
        c.total = total;
    } else {
        state.removal.report(c);
        c.offset = 0;
        c.count = s.book().count as u32;
        c.total = c.count;
        for (entry, row) in c.entries.iter_mut().zip(s.book().entries()) {
            *entry = row.entry;
            if s.issues != 0 {
                entry.flags |= catalog::LOCKED;
            }
        }
    }
    Ok(c.count as i32)
}
fn calculate(state: &mut State, s: &Snapshot, c: &mut Catalog, bits: u64) -> Result<i32> {
    let pkg = s.one(bits)?.entry.package;
    state.detail = true;
    let i = bits.trailing_zeros() as usize;
    if !state
        .scan
        .as_ref()
        .is_some_and(|scan| scan.package == pkg && scan.revision == s.revision)
    {
        state.scan = Some(size::Scan::new(pkg, s.revision));
    }
    let scan = state.scan.as_mut().ok_or(-5)?;
    // The first directory walk belongs to a settled owner tick, not the
    // frame constructing the incoming page.
    c.entries[i].bytes = scan.result.unwrap_or(Err(-11))?;
    Ok(0)
}
unsafe fn edit(
    state: &mut State,
    s: &mut Snapshot,
    c: &mut Catalog,
    op: u32,
    bits: u64,
) -> Result<i32> {
    let mode = matches!(op, DEEP | NORMAL);
    let exclusion = matches!(op, EXCLUDE | INCLUDE);
    #[cfg(not(chaos_n67))]
    let mut released = 0;
    if mode {
        s.deep = op == DEEP;
    }
    if matches!(op, HIDE | SHOW | EXCLUDE | INCLUDE) {
        let flag = if exclusion { EXCLUDED } else { HIDDEN };
        for i in 0..s.book().count {
            if bits & bit(i) == 0 {
                continue;
            }
            let entry = &mut s.book_mut().rows[i].entry;
            if matches!(op, HIDE | EXCLUDE) {
                entry.flags |= flag;
            } else {
                #[cfg(not(chaos_n67))]
                if op == SHOW && entry.hidden() {
                    released |= bit(i);
                }
                entry.flags &= !flag;
            }
        }
    }
    s.save(!exclusion, exclusion, mode)?;
    state.watching = s.watch_hidden();
    for (i, row) in s.book().entries().iter().enumerate() {
        if if mode || op == REAPPLY {
            !row.entry.hidden() || row.entry.locked()
        } else {
            bits & bit(i) == 0
        } {
            continue;
        }
        #[cfg(not(chaos_n67))]
        if row.scoped && !exclusion {
            // A manager action changes the manual preference. It cannot
            // release a separate active policy by toggling the same item.
            access::inventory_changed(row, released & bit(i) != 0);
        }
        if !exclusion && (!row.scoped || row.entry.hidden())
            && registry::visibility(row, op == REAPPLY).is_err() {
            c.entries[i].flags |= RESTART;
            c.status |= INCOMPLETE;
        }
        c.set(i, true);
    }
    state.retries = 0;
    state.last = if c.status & INCOMPLETE != 0 && state.watching {
        None
    } else {
        registry::signature().ok()
    };
    Ok(c.accepted())
}
unsafe fn remove(state: &mut State, s: &mut Snapshot, c: &mut Catalog, bits: u64) -> Result<i32> {
    if !cube_pages::app_permit(state.owner, &s.revision, bits) {
        return Err(-13);
    }
    let mut requests = 0;
    let mut first_error = -2;
    for (i, row) in s.book().entries().iter().enumerate() {
        if bits & bit(i) == 0 {
            continue;
        }
        if let Err(e) = registry::can_uninstall(row) {
            c.set(i, false);
            first_error = e;
        } else {
            requests |= bit(i);
        }
    }
    if requests == 0 {
        return Err(first_error);
    }
    s.prepare_uninstall(requests)?;
    state.removal.begin(bits);
    for (i, row) in s.book().entries().iter().enumerate() {
        if requests & bit(i) == 0 {
            continue;
        }
        let accepted = registry::uninstall(row).is_ok();
        if accepted {
            state.removal.accept(i, row.entry.package);
        }
        c.set(i, accepted);
    }
    state.delay = 1;
    state.last = None;
    Ok(c.accepted())
}
unsafe fn execute(owner: u32, op: u32, out: *mut Catalog, size: u32) -> Result<i32> {
    #[cfg(not(chaos_n67))]
    if access::querying() {
        return Err(-13);
    }
    if !cube_runtime::service_owner(owner) {
        return Err(-13);
    }
    let index = cube_runtime::owner_index(owner).ok_or(-13)?;
    let reader = !cfg!(chaos_n67) && Some(index) == cube_intake::extension_slot()
        && cube_intake::service_role(index) == 4;
    if reader {
        if !matches!(op, LIST | SIZE | OPEN) || !cube_pages::callback_owner(owner) {
            return Err(-13);
        }
    } else if cube_intake::service_role(index) != ROLE {
        return Err(-13);
    }
    let state = if reader {
        &mut *ptr::addr_of_mut!(READER)
    } else {
        let state = &mut *ptr::addr_of_mut!(STATE);
        match op {
            ATTACH if cube_runtime::starting(owner) && state.owner == 0 => {
                state.owner = owner;
                state.delay = 2;
                return Ok(0);
            }
            DETACH if cube_runtime::stopping(owner) && state.owner == owner => {
                *state = State::EMPTY;
                return Ok(0);
            }
            LIST..=SYSTEM if state.owner == owner && cube_pages::callback_owner(owner) => {}
            _ => return Err(-13),
        }
        state
    };
    let (image, current) = cube_runtime::active(index).ok_or(-13)?;
    if current != owner
        || (!matches!(op, LIST | SIZE | SYSTEM | CONFIRM) && !cube_pages::event_owner(owner))
    {
        return Err(-13);
    }
    if size as usize != mem::size_of::<Catalog>()
        || !out.is_aligned()
        || !image.contains_writable(out as usize, size as usize)
    {
        return Err(-22);
    }
    if reader {
        state.owner = owner;
        if (*ptr::addr_of!(STATE)).removal.busy() && op != LIST {
            return Err(-115);
        }
    }
    let c = &mut *out;
    c.status = 0;
    c.succeeded = [0; 2];
    c.failed = [0; 2];
    if state.removal.busy() && !matches!(op, LIST | SYSTEM | SIZE) {
        return Err(-115);
    }
    let rendering = !reader && !cube_pages::event_owner(owner);
    if rendering && op == SIZE {
        if let Some((_, list)) = (&*ptr::addr_of!(RENDER_LIST)).as_ref()
            .filter(|(source, _)| *source == owner)
        {
            if c.version != 1 { return Err(-71); }
            let bits = c.mask();
            list.validate(&c.revision, bits, false)?;
            return calculate(state, list, c, bits);
        }
    }
    RENDER_LIST = None;
    // This is a visual handoff only. Consuming the preview here prevents
    // any later operation from using it as a source of authority.
    // A size completion redraws just the current detail. The previous
    // revision is already checked before starting the scan. Do not parse
    // every package again to change the one size label.
    let size_redraw = mem::take(&mut state.size_redraw)
        && state.detail && !cube_pages::changing_page(owner);
    let preview = state.preview.take().filter(|p| {
        rendering && op == LIST && !state.removal.busy()
            && (size_redraw || cube_pages::changing_page(owner)) && p.fresh(crate::platform::motion_milliseconds())
    });
    state.recheck = preview.as_ref().map(|p| (p.at, journal::DisplayCheck::new()));
    let mut s = match preview {
        Some(preview) => preview.rows,
        None if matches!(op, LIST | SYSTEM | SIZE) => Snapshot::listing()?,
        None => Snapshot::load()?,
    };
    if !reader && s.issues & catalog::INVALID_ACTIVE != 0 {
        let start = s.book().count;
        registry::supplement(s.book_mut());
        // Bind detail indices to the exact registry order as well as the files.
        let mut hash = Sha256::new();
        hash.update(s.revision);
        for row in &s.book().entries()[start..] {
            hash.update(row.entry.package);
        }
        s.revision = hash.finalize().into();
    }
    if matches!(op, LIST | SYSTEM) {
        let result = read(state, &s, c, op == SYSTEM)?;
        if rendering && op == LIST {
            RENDER_LIST = Some((owner, s));
        }
        return Ok(result);
    }
    if c.version != 1 {
        return Err(-71);
    }
    let bits = c.mask();
    if matches!(op, DEEP | NORMAL | REAPPLY) {
        if s.revision != c.revision {
            return Err(STALE);
        }
        if bits != 0 {
            return Err(-22);
        }
    } else {
        s.validate(&c.revision, bits, !matches!(op, SIZE | OPEN))?;
    }
    match op {
        SIZE => calculate(state, &s, c, bits),
        OPEN => {
            let row = s.one(bits)?;
            if reader && row.entry.locked() {
                return Err(-13);
            }
            s.check()?;
            #[cfg(not(chaos_n67))]
            access::launch(row, s.receipt(row), reader)?;
            #[cfg(chaos_n67)]
            registry::launch(row)?;
            Ok(1)
        }
        HIDE..=REAPPLY => edit(state, &mut s, c, op, bits),
        CONFIRM => {
            let label = if bits.is_power_of_two() {
                name(&s.one(bits)?.entry.name)
            } else {
                b""
            };
            Ok(cube_pages::app_prompt(owner, &s.revision, bits, label))
        }
        UNINSTALL => remove(state, &mut s, c, bits),
        _ => Err(-22),
    }
}
pub(crate) unsafe extern "C" fn command(owner: u32, op: u32, out: *mut Catalog, size: u32) -> i32 {
    execute(owner, op, out, size).unwrap_or_else(|e| e)
}
/// 150 ms owner timer. Bound detail scans and display checks separately.
/// A hidden manager can prepare rows only while Home or More is settled.
pub(crate) unsafe fn tick() {
    #[cfg(not(chaos_n67))]
    access::tick();
    let moving =
        cube_pages::pending_redraw() || cube_pages::transitioning() || crate::navigation::pending()
        || crate::scroll_indicator::moving();
    let reader = &mut *ptr::addr_of_mut!(READER);
    if reader.owner != 0 {
        if !reader.detail || !cube_pages::visible_owner(reader.owner) {
            reader.scan = None;
        } else if !moving && reader.scan.as_mut().is_some_and(|s| s.advance()) {
            cube_pages::refresh_owner(reader.owner);
        }
    }
    let state = &mut *ptr::addr_of_mut!(STATE);
    if state.owner == 0 {
        return;
    }
    let visible = cube_pages::visible_owner(state.owner);
    let mut checking = visible && !moving && state.recheck.is_some();
    if !visible {
        state.size_redraw = false;
        state.recheck = None;
        if state.removal.busy() || state.suspended {
            state.preview = None;
        } else if let Some(preview) = state.preview.as_mut() {
            let idle_entry = !moving && state.last.is_some()
                && (crate::homepage::settled() || cube_pages::on_tools_list());
            // When Chaos is in the background, only age the lease at the
            // normal registry cadence. Do no speculative IO during navigation.
            if !idle_entry && (moving || state.delay != 0) {
                preview.cancel_renewal();
            } else {
                match preview.prepare(idle_entry, crate::platform::motion_milliseconds()) {
                    Ok(worked) => checking = worked,
                    Err(_) => {
                        state.preview = None;
                        checking = true;
                    }
                }
            }
        }
    } else if checking {
        // A partial comparison may not renew a preview or start a size scan.
        // A navigation or an action replaces the check with the render it owns.
        let result = match (&mut state.recheck, &state.preview) {
            (Some((_, check)), Some(old)) => check.advance(&old.rows.revision),
            _ => Err(STALE),
        };
        match result {
            Ok(None) => {}
            Ok(Some(true)) => {
                state.recheck = None;
                if let (Some(verified), Some(now)) =
                    (state.preview.as_mut(), crate::platform::motion_milliseconds())
                {
                    verified.at = now;
                }
            }
            Ok(Some(false)) | Err(_) => {
                state.recheck = None;
                state.scan = None;
                state.preview = None;
                cube_pages::refresh_owner(state.owner);
            }
        }
    }
    if !visible || !state.detail {
        state.scan = None;
    } else if !moving && !checking && state.scan.as_mut().is_some_and(|s| s.advance()) {
        state.size_redraw = true;
        cube_pages::refresh_owner(state.owner);
    }
    if state.removal.tick() {
        state.last = None;
        state.delay = 0;
        state.watching = true;
        if visible {
            cube_pages::refresh_owner(state.owner);
        }
    } else if state.removal.busy() {
        return;
    }
    // Keep removals and capability revocations responsive, but leave
    // registry scans and disk reconciliation until after the reveal.
    if moving || checking || state.size_redraw { return; }
    if state.delay > 0 {
        state.delay -= 1;
        return;
    }
    state.delay = 19;
    if !state.watching && !visible {
        return;
    }
    let Ok(signature) = registry::signature() else {
        return;
    };
    if state.last == Some(signature) {
        return;
    }
    // The registry changed. Never retain the old rows if reading or
    // reconciling their replacement fails.
    if !visible { state.preview = None; }
    let s = match Snapshot::load() {
        Ok(s) => s,
        Err(BAD | -75 | -117) => {
            // A damaged/oversized catalog needs a new registration or a
            // successful foreground read, not another disk scan every 3 s.
            state.suspended = true;
            state.last = Some(signature);
            return;
        }
        Err(_) => return,
    };
    state.suspended = false;
    state.watching = s.watch_hidden();
    let migrate = s.needs_migration();
    let mut pending = migrate && s.save(true, false, false).is_err();
    for row in s
        .book()
        .entries()
        .iter()
        .filter(|r| r.entry.hidden() && !r.entry.locked())
    {
        pending |= registry::visibility(row, false).is_err();
    }
    let changed = state.last.is_some() || migrate;
    // Firmware can install a node before its quick-app context becomes
    // available. Retry on the slow cadence without polling storage forever.
    if pending && state.retries < 3 {
        state.retries += 1;
        state.last = None;
        state.watching = true;
    } else {
        state.retries = 0;
        state.last = registry::signature().ok();
    }
    if visible && changed {
        cube_pages::refresh_owner(state.owner);
    } else if !visible && !pending && !migrate {
        state.preview = Preview::capture(s);
    }
}
