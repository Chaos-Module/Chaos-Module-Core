//! UI-thread card layout. Resolve a saved ID against the current approval table
//! and live registrations on each render. No module pointer is persisted.
mod order;
mod storage;
use crate::{cube_input, cube_intake, cube_pages, cube_readouts};
use core::ptr;
pub(crate) use order::Edit;
use order::{Entry, Key, Order};

const _: () = assert!(cube_intake::COUNT + cube_readouts::LIMIT <= order::CAPACITY);
static mut CURRENT: Order = Order::EMPTY;
static mut WORK: Order = Order::EMPTY;
static mut LOADED: bool = false;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Source {
    Tool(u8),
    Readout(u8),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Item {
    pub slot: u8,
    pub source: Source,
    pub pinned: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    More,
    Hidden,
    Readouts,
    Home,
}

fn owner(k: &Key) -> Option<usize> {
    (0..cube_intake::COUNT).find(|&i| cube_intake::module_id(i) == Some(k.module()))
}
unsafe fn readout(index: usize, key: u32) -> Option<usize> {
    (0..cube_readouts::LIMIT).find(|&n| {
        cube_readouts::registered(n).is_some_and(|(i, spec)| i == index && spec.key == key)
    })
}
unsafe fn resolve(slot: usize, entry: Entry) -> Option<Item> {
    let index = owner(&entry.key)?;
    let source = if let Some(key) = entry.key.readout {
        Source::Readout(readout(index, key)? as u8)
    } else {
        if cube_intake::extension_slot() == Some(index) || cube_input::managed_only(index) || !cube_pages::has_tool(index) {
            return None;
        }
        Source::Tool(index as u8)
    };
    Some(Item {
        slot: slot as u8,
        source,
        pinned: entry.pinned(),
    })
}

unsafe fn ensure(current: &mut Order, owner_id: usize, readout_key: Option<u32>) {
    let Some(key) = cube_intake::module_id(owner_id).and_then(|id| Key::new(id, readout_key))
    else {
        return;
    };
    if current.ensure(key).is_some() {
        return;
    }
    // Only at capacity can removed modules and obsolete contribution keys
    // make room for incoming cards. Never discard a live registration.
    current.prune(|k| owner(k).is_some_and(|i| k.readout.is_none_or(|n| readout(i, n).is_some())));
    current.ensure(key);
}

pub(crate) unsafe fn sync() {
    let current = &mut *ptr::addr_of_mut!(CURRENT);
    if !LOADED {
        let work = &mut *ptr::addr_of_mut!(WORK);
        if let Ok(valid) = storage::load(work) {
            if valid {
                current.copy_from(work);
            }
            LOADED = true;
        }
    }
    // Apply presentation defaults only to new, officially bundled IDs. A
    // saved record wins even when its module was once inactive or unpinned.
    for &i in cube_intake::INITIAL_HOME_TOOLS {
        let Some(key) = cube_intake::module_id(i).and_then(|id| Key::new(id, None)) else {
            continue;
        };
        if current.find(key).is_none() {
            ensure(current, i, None);
            if let Some(index) = current.find(key) {
                current.apply(index, Edit::Pin(true));
            }
        }
    }
    // Reserve the approved tool order before activation finishes. The view
    // still requires actual pages and excludes manager-only input providers.
    for i in 0..cube_intake::COUNT {
        if cube_intake::extension_slot() != Some(i) { ensure(current, i, None); }
    }
    for n in 0..cube_readouts::LIMIT {
        if let Some((index, spec)) = cube_readouts::registered(n) {
            ensure(current, index, Some(spec.key));
        }
    }
}

/// Take a compact snapshot of indices. A caller may now render components or
/// invoke a page title callback without holding a borrow of the layout.
pub(crate) unsafe fn each(section: Section, mut show: impl FnMut(Item)) {
    let mut slots = [0u8; order::CAPACITY];
    let mut n = 0;
    {
        let current = &*ptr::addr_of!(CURRENT);
        if matches!(section, Section::Home | Section::Readouts) {
            for (i, entry) in current.home() {
                if entry.key.readout.is_some() != (section == Section::Readouts) {
                    continue;
                }
                slots[n] = i as u8;
                n += 1;
            }
        } else {
            for (i, e) in current.entries().iter().enumerate() {
                if e.key.readout.is_none() && e.hidden == (section == Section::Hidden) {
                    slots[n] = i as u8;
                    n += 1;
                }
            }
        }
    }
    for &i in &slots[..n] {
        let Some(entry) = (&*ptr::addr_of!(CURRENT))
            .entries()
            .get(i as usize)
            .copied()
        else {
            continue;
        };
        if let Some(item) = resolve(i as usize, entry) {
            show(item);
        }
    }
}

pub(crate) unsafe fn offers(index: usize, section: Section) -> bool {
    let Some(key) = cube_intake::module_id(index).and_then(|id| Key::new(id, None)) else {
        return false;
    };
    let current = &*ptr::addr_of!(CURRENT);
    let Some(i) = current.find(key) else {
        return false;
    };
    let entry = current.entries()[i];
    let present = match section {
        Section::Readouts => false,
        Section::Home => entry.pinned(),
        Section::More => !entry.hidden,
        Section::Hidden => entry.hidden,
    };
    present && resolve(i, entry).is_some()
}

pub(crate) unsafe fn change(item: Item, edit: Edit) -> bool {
    let current = &mut *ptr::addr_of_mut!(CURRENT);
    let slot = item.slot as usize;
    if !LOADED || current.entries().get(slot).and_then(|&e| resolve(slot, e)) != Some(item) {
        return false;
    }
    if let Edit::Move { to, .. } = edit {
        if !current
            .entries()
            .get(to)
            .is_some_and(|&e| resolve(to, e).is_some())
        {
            return false;
        }
    }
    let work = &mut *ptr::addr_of_mut!(WORK);
    work.copy_from(current);
    if !work.apply(slot, edit) || !storage::save(work) {
        return false;
    }
    current.copy_from(work);
    crate::homepage::changed();
    true
}

impl Source {
    /// Bound the title borrow to a single render. In particular the drag
    /// overlay must never store a pointer into an unloaded module.
    pub(crate) unsafe fn with_title(self, render: impl FnOnce(&[u8])) {
        match self {
            Self::Tool(index) => cube_pages::with_tool_title(index as usize, render),
            Self::Readout(slot) => {
                if let Some((_, spec)) = cube_readouts::registered(slot as usize) {
                    render(&spec.title);
                }
            }
        }
    }
}
