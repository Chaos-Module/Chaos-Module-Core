//! Exact-target type and image backend. Role assignments are tied to the
//! approved archive, never to a name received from a caller.
mod font;
mod frames;
mod icons;
mod indexed;
mod mapping;
mod play;
mod storage;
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
pub(crate) unsafe fn provider(kind: u8) -> Option<usize> {
    (0..cube_intake::COUNT)
        .find(|&i| cube_intake::theme_role(i) == kind && cube_runtime::active(i).is_some())
}
unsafe fn clear(k: usize) -> Result<(), i32> {
    if k == 0 {
        font::release()?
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
unsafe fn handle(owner: u32, op: u32, kind: u32, v: u32, out: *mut List) -> Result<i32, i32> {
    if !(1..=3).contains(&kind) || !cube_runtime::service_owner(owner) {
        return Err(-13);
    }
    let k = (kind - 1) as usize;
    if op == 2 && k < 2 && STATE[k].owner == owner && cube_runtime::stopping(owner) {
        clear(k)?;
        if k == 1 {
            icons::set_app(0)?
        }
        STATE[k] = EMPTY;
        return Ok(0);
    }
    let role = cube_runtime::owner_index(owner).map_or(0, cube_intake::theme_role);
    if role == 0 {
        return Err(-13);
    }
    if !LOADED {
        PREF = Pref::load();
        LOADED = true
    }
    let event = cube_pages::event_owner(owner);
    if role == 3 {
        return match (op, kind) {
            (9, 1 | 2) => Ok(provider(kind as u8).is_some() as i32),
            (10, 1 | 2) if event => Ok(cube_pages::open_related(
                owner,
                provider(kind as u8).ok_or(-2)?,
            )),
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
    if role as u32 != kind || k > 1 {
        return Err(-13);
    }
    if op == 1 && cube_runtime::starting(owner) && STATE[k].owner == 0 {
        let slot = PREF.slots[k];
        STATE[k] = State {
            owner,
            job: (PREF.flags & (1 << k) != 0 && slot != 0).then_some(slot),
            ..EMPTY
        };
        if k == 1 {
            if let Err(e) = icons::set_app(PREF.app) {
                STATE[k].error = e;
            }
        }
        return Ok(0);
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
            STATE[k].job = Some(slot);
            STATE[k].retries = 0;
            STATE[k].error = 0;
            STATE[k].starting = false;
            Ok(0)
        }
        5 if s.selected == slot => Ok(cube_pages::theme_prompt(owner, role, slot, &name)),
        6 if event && s.selected == slot && cube_pages::theme_permit(owner, role, slot, &name) => {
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
unsafe fn advance(k: usize, slot: u8, now: u32) -> Result<bool, i32> {
    if !STATE[k].starting {
        if Catalog::load(k)?.names[slot as usize - 1][0] == 0 {
            return Err(-2);
        }
        select(k, slot)?;
    }
    if k == 0 && !font::tick(now)? {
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
            match advance(k, slot, now) {
                Ok(false) | Err(-11) if s.retries < 80 => {
                    STATE[k].retries += 1;
                    continue;
                }
                Ok(true) => STATE[k].error = 0,
                result => {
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
            let _ = font::tick(now);
        }
    }
}
