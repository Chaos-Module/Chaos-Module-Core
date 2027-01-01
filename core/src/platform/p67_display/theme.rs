//! Exact-target type and image backend. Role assignments are tied to the
//! approved archive, never to a name received from a caller.
#[cfg_attr(any(chaos_p65, chaos_n67), path = "theme/delivery.rs")]
mod delivery;
#[cfg_attr(any(chaos_p65, chaos_n67), path = "theme/font.rs")]
mod font;
#[cfg_attr(any(chaos_p65, chaos_n67), path = "theme/frames.rs")]
mod frames;
#[cfg_attr(any(chaos_p65, chaos_n67), path = "theme/icons.rs")]
mod icons;
#[cfg_attr(any(chaos_p65, chaos_n67), path = "theme/indexed.rs")]
mod indexed;
#[cfg(chaos_n67)]
#[path = "theme/lvgl8.rs"]
mod lvgl8;
#[cfg_attr(any(chaos_p65, chaos_n67), path = "theme/mapping.rs")]
mod mapping;
#[cfg_attr(any(chaos_p65, chaos_n67), path = "theme/play.rs")]
mod play;
#[cfg_attr(any(chaos_p65, chaos_n67), path = "theme/registry.rs")]
mod registry;
#[cfg_attr(any(chaos_p65, chaos_n67), path = "theme/sfnt.rs")]
mod sfnt;
#[cfg_attr(any(chaos_p65, chaos_n67), path = "theme/storage.rs")]
pub(super) mod storage;
use crate::{cube_intake, cube_pages, cube_runtime, generated_symbols::SYMBOLS as S, platform};
use core::ptr;
use storage::{read, Catalog, Pref};
unsafe fn word(p: u32, offset: u32) -> u32 {
    ptr::read_volatile((p + offset) as *const u32)
}
fn valid(p: u32, size: usize) -> bool {
    super::data_range(p as usize, size)
}
#[repr(C)]
pub(crate) struct List {
    names: [[u8; 13]; 8],
    selected: u32,
    pending: u32,
    error: i32,
}
const _: () = assert!(core::mem::size_of::<List>() == 116);
#[derive(Clone, Copy)]
struct State {
    owner: u32,
    selected: u8,
    job: Option<u8>,
    starting: bool,
    retries: u8,
    error: i32,
}
const EMPTY: State = State {
    owner: 0,
    selected: 0,
    job: None,
    starting: false,
    retries: 0,
    error: 0,
};
static mut STATE: [State; 2] = [EMPTY; 2];
static mut PREF: Pref = Pref::DEFAULT;
static mut LOADED: bool = false;
unsafe fn save(new: Pref) -> Result<(), i32> {
    new.save()?;
    PREF = new;
    Ok(())
}
// A page is registered by the approved provider during activation. Resolve
// the owner again on tap, since a module can stop while Settings is visible.
static mut APP_PAGE: u32 = 0;
pub(crate) unsafe fn app_page() -> Option<(usize, u32)> {
    let owner = STATE[1].owner;
    let index = cube_runtime::owner_index(owner)?;
    let (image, live) = cube_runtime::active(index)?;
    (owner != 0 && live == owner && APP_PAGE < image.pages?.count).then_some((index, APP_PAGE))
}

#[cfg(chaos_application_service)]
pub(crate) unsafe fn validate_delivery_file(kind: u8, name: &[u8], path: &[u8]) -> Result<(), i32> {
    match kind {
        1 => sfnt::check(path),
        2 if name == b"animations.bin" => icons::validate_delivery_animation(path),
        2 => icons::validate_delivery_image(path),
        _ => Err(-22),
    }
}

#[cfg(chaos_application_service)]
pub(crate) unsafe fn delivery_catalog(kind: u8) -> Result<[u8; 128], i32> {
    if !(1..=2).contains(&kind) {
        return Err(-22);
    }
    storage::Catalog::load(usize::from(kind - 1)).map(|catalog| catalog.raw())
}

/// Publish a validated Android resource package into the same fixed-slot
/// catalog used by the System Appearance module. The caller owns a private
/// staging directory and supplies the catalog bytes observed at BEGIN so a
/// concurrent local edit cannot be overwritten.
#[cfg(chaos_application_service)]
pub(crate) unsafe fn publish_delivery(
    kind: u8,
    package_name: &[u8],
    source: &[u8],
    file_count: u16,
    has_asset: bool,
    base_catalog: [u8; 128],
) -> Result<(), i32> {
    if !(1..=2).contains(&kind) || file_count == 0 || !has_asset {
        return Err(-22);
    }
    let kind = usize::from(kind - 1);
    let mut catalog = storage::Catalog::load(kind)?;
    if catalog.raw() != base_catalog {
        return Err(-116);
    }
    let slot = catalog.reserve(package_name)?;
    let mut target = [0u8; 96];
    let target = storage::path(kind, slot, b"", &mut target);
    if kind == 1 && platform::directory::directory_exists(target) == Some(true) {
        return Err(-17);
    }
    if !platform::native_modules::rename_path(source, target) {
        return Err(-5);
    }
    if let Err(error) = catalog.publish(kind) {
        if kind == 0 {
            platform::native_modules::unlink_if_present(target);
        } else {
            remove_delivery_tree(target);
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(chaos_application_service)]
unsafe fn remove_delivery_tree(path: &[u8]) {
    let path_end = path
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(path.len());
    let path = &path[..path_end];
    let mut rows = [chaos_sdk::DirectoryEntry::EMPTY; 16];
    let mut offset = 0;
    loop {
        let count = platform::directory::read_cube_directory(
            path.strip_prefix(b"/data/").unwrap_or(path),
            offset,
            &mut rows,
        );
        if count <= 0 {
            break;
        }
        for row in &rows[..count as usize] {
            let Some(name) = row.name_bytes() else {
                continue;
            };
            let mut child = [0u8; 128];
            let mut n = 0;
            while n < path.len() && path[n] != 0 {
                child[n] = path[n];
                n += 1;
            }
            if n + 1 + name.len() + 1 > child.len() {
                continue;
            }
            child[n] = b'/';
            child[n + 1..n + 1 + name.len()].copy_from_slice(name);
            child[n + 1 + name.len()] = 0;
            if row.kind == chaos_sdk::ENTRY_DIRECTORY {
                remove_delivery_tree(&child[..=n + name.len() + 1]);
                platform::directory::remove_empty_directory(&child[..=n + name.len() + 1]);
            } else {
                platform::native_modules::unlink_if_present(&child[..=n + name.len() + 1]);
            }
        }
        if count < rows.len() as i32 {
            break;
        }
        offset += count as u32;
    }
    platform::directory::remove_empty_directory(path);
}

unsafe fn attach(owner: u32, page: u32) -> Result<i32, i32> {
    if !cube_runtime::starting(owner)
        || page == 0
        || page >= 256
        || STATE[0].owner != 0
        || STATE[1].owner != 0
    {
        return Err(-13);
    }
    APP_PAGE = page;
    for k in 0..2 {
        let slot = PREF.slots[k];
        STATE[k] = State {
            owner,
            job: (PREF.flags & (1 << k) != 0 && slot != 0).then_some(slot),
            ..EMPTY
        };
    }
    delivery::attach();
    if let Err(e) = icons::set_app(PREF.app) {
        STATE[1].error = e;
    }
    Ok(0)
}

unsafe fn detach(owner: u32) -> Result<i32, i32> {
    if !cube_runtime::stopping(owner) || STATE[0].owner != owner || STATE[1].owner != owner {
        return Err(-13);
    }
    // Keep both owners and all pending work until every native reference is
    // safely detached. A busy face must never be closed from a failed stop.
    let old_app = icons::app();
    let old_pack = icons::slot();
    icons::set_app(0)?;
    if let Err(e) = icons::select(0).and_then(|_| font::release()) {
        let _ = icons::select(old_pack);
        let _ = icons::set_app(old_app);
        return Err(e);
    }
    delivery::stop();
    APP_PAGE = 0;
    STATE = [EMPTY; 2];
    Ok(0)
}
unsafe fn clear(k: usize) -> Result<(), i32> {
    if k == 0 {
        font::release()?;
        delivery::cancel_receipt();
    } else {
        icons::select(0)?
    }
    let s = STATE[k];
    STATE[k] = State {
        owner: s.owner,
        ..EMPTY
    };
    Ok(())
}
unsafe fn select(k: usize, slot: u8) -> Result<(), i32> {
    if slot == 0 {
        clear(k)?
    } else if k == 0 {
        let mut buf = [0; 96];
        font::start(slot, storage::path(0, slot, b"", &mut buf))?;
        STATE[k].starting = true;
    } else {
        icons::select(slot)?;
    }
    Ok(())
}
unsafe fn queue(k: usize, slot: u8) {
    STATE[k].job = Some(slot);
    STATE[k].retries = 0;
    STATE[k].error = 0;
    STATE[k].starting = false;
}
unsafe fn handle(owner: u32, op: u32, kind: u32, v: u32, out: *mut List) -> Result<i32, i32> {
    if !(1..=3).contains(&kind) || !cube_runtime::service_owner(owner) {
        return Err(-13);
    }
    let k = (kind - 1) as usize;
    if (op, kind) == (14, 3) {
        return detach(owner);
    }
    let role = cube_runtime::owner_index(owner).map(cube_intake::service_role);
    if role == Some(5) {
        // A separate, event-only request. Never grant catalog access, switch
        // a live image, or write a preference if the provider is unavailable.
        if (op, kind, v) != (15, 2, 1) || !out.is_null() || !cube_pages::event_owner(owner) {
            return Err(-13);
        }
        app_page().ok_or(-19)?;
        icons::check_animation()?;
        let current = Pref::load_checked()?;
        save(Pref { app: 1, ..current })?;
        return Ok(0);
    }
    if role != Some(3) {
        return Err(-13);
    }
    if !LOADED {
        PREF = Pref::load();
        LOADED = true
    }
    let event = cube_pages::event_owner(owner);
    if kind == 3 {
        return match (op, kind) {
            (13, 3) => attach(owner, v),
            (11, 3) => Ok(PREF.flags as i32),
            (12, 3) if v <= 7 && event => {
                save(Pref {
                    flags: v as u8,
                    ..PREF
                })?;
                Ok(0)
            }
            _ => Err(-13),
        };
    }
    let s = STATE[k];
    if s.owner != owner {
        return Err(-13);
    }
    if op == 7 && k == 1 {
        return Ok(icons::app() as i32);
    }
    if op == 8 && k == 1 && event && v <= 3 {
        let old = icons::app();
        icons::set_app(v as u8)?;
        if let Err(e) = save(Pref {
            app: v as u8,
            ..PREF
        }) {
            icons::set_app(old)?;
            return Err(e);
        }
        return Ok(0);
    }
    if out.is_null() || !out.is_aligned() || v > 8 {
        return Err(-22);
    }
    if op == 4 && event && v == 0 {
        clear(k)?;
        let mut pref = PREF;
        pref.slots[k] = 0;
        save(pref)?;
        return Ok(0);
    }
    let c = Catalog::load(k)?;
    if op == 0 {
        out.write(List {
            names: c.names,
            selected: s.selected as u32,
            pending: s.job.is_some() as u32,
            error: s.error,
        });
        return Ok(0);
    }
    if v == 0 || s.job.is_some() {
        return Err(-16);
    }
    let slot = v as u8;
    let name = c.names[v as usize - 1];
    if name[0] == 0 || (*out).names != c.names {
        return Err(-116);
    }
    match op {
        4 if event => {
            if k == 0 {
                delivery::cancel_receipt();
            }
            queue(k, slot);
            Ok(0)
        }
        5 if s.selected == slot => Ok(cube_pages::theme_prompt(owner, kind as u8, slot, &name)),
        6 if event
            && s.selected == slot
            && cube_pages::theme_permit(owner, kind as u8, slot, &name) =>
        {
            clear(k)?;
            let mut pref = PREF;
            pref.slots[k] = 0;
            save(pref)?;
            c.remove(k, slot)?;
            Ok(0)
        }
        _ => Err(-13),
    }
}
pub(crate) unsafe extern "C" fn command(
    owner: u32,
    op: u32,
    kind: u32,
    value: u32,
    out: *mut List,
) -> i32 {
    handle(owner, op, kind, value, out).unwrap_or_else(|e| e)
}
unsafe fn advance(k: usize, slot: u8) -> Result<bool, i32> {
    if !STATE[k].starting {
        if Catalog::load(k)?.names[slot as usize - 1][0] == 0 {
            return Err(-2);
        }
        select(k, slot)?;
    }
    if k == 0 && !font::tick()? {
        return Ok(false);
    }
    if PREF.slots[k] != slot {
        let mut pref = PREF;
        pref.slots[k] = slot;
        save(pref)?;
    }
    STATE[k].selected = slot;
    Ok(true)
}
pub(crate) unsafe fn tick() {
    let now = platform::motion_milliseconds().unwrap_or(0);
    icons::maintenance(now);
    for k in 0..2 {
        let s = STATE[k];
        if s.owner == 0 {
            continue;
        }
        if let Some(slot) = s.job {
            match advance(k, slot) {
                Ok(false) | Err(-11) if s.retries < 80 => {
                    STATE[k].retries += 1;
                    continue;
                }
                Ok(true) => STATE[k].error = 0,
                result => {
                    if k == 0 {
                        delivery::cancel_receipt();
                    }
                    if STATE[k].starting || k == 1 && icons::slot() != s.selected {
                        let _ = clear(k);
                    }
                    STATE[k].error = result.err().unwrap_or(-16)
                }
            }
            STATE[k].job = None;
            STATE[k].starting = false;
            cube_pages::refresh_owner(s.owner);
        } else if k == 0 && s.selected != 0 {
            let _ = font::tick();
        }
    }
}
