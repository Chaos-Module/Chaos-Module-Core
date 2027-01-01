//! Apply artwork to live native images. Never replace the registry string or
//! write a firmware-owned path. On teardown restore the original copied path
//! or retrieve the calendar descriptor from its current registry entry.
use super::super::home;
use super::{
    mapping::{RULES, STEMS},
    platform, play, read,
    registry::original,
    storage, word, S,
};
use core::{ffi::c_void, ptr};
use platform::directory;
const ASSETS: [&[u8]; 4] = [
    b"",
    b"/data/cube/system_appearance/resources/assets/chaos.dgf\0",
    b"/data/cube/system_appearance/resources/assets/dark-potato.bin\0",
    b"/data/cube/system_appearance/resources/assets/dark-icon.bin\0",
];
const OWN: usize = STEMS.len() + RULES.len();
// The exact-target asset directory includes a 64-character digest. The
// 98-byte Chaos path plus its terminator exceeds the separate pack path cap.
const SOURCE_BYTES: usize = 128;
const _: () = assert!(crate::app::LAUNCHER_ICON.len() <= SOURCE_BYTES);
const LIMIT: usize = 96;
#[derive(Clone, Copy)]
struct Binding {
    obj: u32,
    index: usize,
    original: [u8; SOURCE_BYTES],
    descriptor: bool,
    player: *mut play::Player,
    source: u32,
    #[cfg(chaos_n67)]
    converted: u32,
    broken: bool,
}
const EMPTY: Binding = Binding {
    obj: 0,
    index: 0,
    original: [0; SOURCE_BYTES],
    descriptor: false,
    player: ptr::null_mut(),
    source: 0,
    #[cfg(chaos_n67)]
    converted: 0,
    broken: false,
};
static mut VIEWS: [Binding; LIMIT] = [EMPTY; LIMIT];
static mut PACK: u8 = 0;
static mut APP: u8 = 0;
static mut ANIM: [u8; 8] = [0; 8];
static mut CACHE: [i8; OWN] = [0; OWN];
static mut TIMER: *mut c_void = ptr::null_mut();
static mut RETIRING: u8 = 0;
static mut CURSOR: usize = 0;
pub(super) unsafe fn slot() -> u8 {
    PACK
}
pub(super) unsafe fn app() -> u8 {
    APP
}
fn stem(i: usize) -> &'static [u8] {
    if i < STEMS.len() {
        STEMS[i]
    } else {
        RULES[i - STEMS.len()].1
    }
}
fn path(pack: u8, i: usize, animated: bool, out: &mut [u8; 96]) -> &[u8] {
    if i == OWN {
        return unsafe { ASSETS[APP as usize] };
    }
    let mut suffix = [0; 68];
    suffix[0] = b'/';
    let name = stem(i);
    suffix[1..1 + name.len()].copy_from_slice(name);
    let tail = if animated {
        b"_anim.bin".as_slice()
    } else {
        b".bin"
    };
    let n = 1 + name.len();
    suffix[n..n + tail.len()].copy_from_slice(tail);
    storage::path(1, pack, &suffix[..n + tail.len()], out)
}
unsafe fn static_image(name: &[u8], poster: bool) -> Result<(), i32> {
    let file = play::File::open(name)?;
    let mut h = [0; 12];
    file.read(0, &mut h)?;
    let w = u16::from_le_bytes([h[4], h[5]]) as usize;
    let height = u16::from_le_bytes([h[6], h[7]]) as usize;
    let pitch = u32::from_le_bytes(h[8..12].try_into().unwrap()) as usize;
    let (bpp, palette) = match h[1] {
        10 => (1, 1024),
        15 => (3, 0),
        16 => (4, 0),
        _ => return Err(-22),
    };
    let len = file.len()?;
    let rle = h[1..4] == [10, 8, 0];
    if h[0] != 25
        || (!rle && h[2..4] != [0, 0])
        || !(1..=512).contains(&w)
        || !(1..=512).contains(&height)
        || poster && (w != 96 || height != 96)
        || !(w * bpp..=w * bpp + 64).contains(&pitch)
        || len > 512 * 1024
        || (!rle && len != 12 + palette + height * pitch)
    {
        return Err(-22);
    }
    if rle {
        super::indexed::validate(len, palette + height * pitch, |at, buf| file.read(at, buf))?;
    }
    Ok(())
}

pub(super) unsafe fn validate_delivery_image(path: &[u8]) -> Result<(), i32> {
    static_image(path, false)
}

pub(super) unsafe fn validate_delivery_animation(path: &[u8]) -> Result<(), i32> {
    play::check(path)
}
unsafe fn animated(i: usize) -> bool {
    if i == OWN {
        APP == 1
    } else {
        i < STEMS.len() && ANIM[i / 8] & (1 << (i % 8)) != 0
    }
}
unsafe fn timer(active: bool) -> Result<(), i32> {
    if active && TIMER.is_null() {
        TIMER = platform::lv_timer_create(paint, 20, ptr::null_mut());
        if TIMER.is_null() {
            return Err(-12);
        }
    } else if !active && !TIMER.is_null() {
        platform::lv_timer_del(TIMER);
        TIMER = ptr::null_mut()
    }
    Ok(())
}
pub(super) unsafe fn check_animation() -> Result<(), i32> {
    play::check(ASSETS[1])
}
pub(super) unsafe fn set_app(choice: u8) -> Result<(), i32> {
    match choice {
        0 => (),
        1 => check_animation()?,
        2 | 3 => static_image(ASSETS[choice as usize], true)?,
        _ => return Err(-22),
    }
    detach(true)?;
    timer(ANIM != [0; 8] || choice == 1)?;
    APP = choice;
    Ok(())
}
pub(super) unsafe fn select(pack: u8) -> Result<(), i32> {
    let mut mask = [0; 8];
    if pack != 0 {
        let mut out = [0; 96];
        let mut manifest = [0; 20];
        match read(
            storage::path(1, pack, b"/animations.bin", &mut out),
            &mut manifest,
            true,
        ) {
            Ok(()) => {
                if &manifest[..12] != b"CIA1\x60\0\x60\0\x26\0\0\0" {
                    return Err(-22);
                }
                mask.copy_from_slice(&manifest[12..]);
                if mask[4] & 0xc0 != 0 || mask[5..] != [0; 3] {
                    return Err(-22);
                }
            }
            Err(-2) => (),
            Err(e) => return Err(e),
        }
        let mut ok = false;
        for i in 0..OWN {
            let anim = i < STEMS.len() && mask[i / 8] & (1 << (i % 8)) != 0;
            if ok && !anim {
                continue;
            }
            match static_image(path(pack, i, false, &mut out), anim) {
                Ok(()) => ok = true,
                Err(-2) if !anim => continue,
                Err(e) => return Err(e),
            }
            if anim {
                play::check(path(pack, i, true, &mut out))?
            }
        }
        if !ok {
            return Err(-2);
        }
    }
    detach(false)?;
    timer(mask != [0; 8] || APP == 1)?;
    PACK = pack;
    CACHE = [0; OWN];
    ANIM = mask;
    Ok(())
}
unsafe fn copy_name(src: u32, out: &mut [u8; SOURCE_BYTES]) -> Option<usize> {
    if !super::super::resource_range(src, out.len()) {
        return None;
    }
    for (n, x) in out.iter_mut().enumerate() {
        let c = ptr::read_volatile((src + n as u32) as *const u8);
        if c == 0 {
            return (n > 0).then_some(n);
        }
        if !(32..127).contains(&c) {
            return None;
        }
        *x = c;
    }
    None
}
unsafe extern "C" fn gone(event: *mut c_void) {
    let obj = platform::motion_event_object(event) as u32;
    for i in 0..LIMIT {
        if VIEWS[i].obj == obj {
            VIEWS[i].obj = 0;
        }
    }
}
unsafe fn detach(own: bool) -> Result<(), i32> {
    for i in 0..LIMIT {
        let b = VIEWS[i];
        if (b.index == OWN) != own {
            continue;
        }
        if b.obj != 0 {
            if home::notice_source(b.obj) == Some(b.source) {
                let src = if b.descriptor {
                    original(69).filter(|&v| v != 0).ok_or(-16)?
                } else {
                    b.original.as_ptr() as u32
                };
                platform::lv_image_set_src(b.obj as _, src as _);
                if VIEWS[i].obj != 0 && home::notice_source(b.obj) == Some(b.source) {
                    // LVGL can reuse the same allocation for a changed file
                    // name. Check bytes before deciding the image is busy.
                    // Never release a descriptor that is still referenced.
                    let mut restored = [0; SOURCE_BYTES];
                    if b.descriptor
                        || !b.player.is_null()
                        || copy_name(b.source, &mut restored).is_none()
                        || restored != b.original
                    {
                        return Err(-16);
                    }
                }
            }
            if VIEWS[i].obj != 0 {
                home::unlisten(b.obj, gone)
            }
        }
        VIEWS[i] = EMPTY;
        play::release(b.player);
        #[cfg(chaos_n67)]
        super::lvgl8::release(b.converted);
    }
    Ok(())
}
unsafe fn attach(obj: u32, launcher: bool) {
    let Some(src) = home::notice_source(obj) else {
        return;
    };
    let mut free = None;
    for i in 0..LIMIT {
        if VIEWS[i].obj == obj {
            if VIEWS[i].source == src {
                return;
            }
            home::unlisten(obj, gone);
            VIEWS[i].obj = 0;
        }
        if VIEWS[i].obj == 0 && free.is_none() {
            free = Some(i)
        }
    }
    let Some(n) = free else { return };
    let mut b = EMPTY;
    let len = copy_name(src, &mut b.original);
    let name = &b.original[..len.unwrap_or(0)];
    let index = if launcher {
        let id = super::super::grid::app_id(obj);
        if cfg!(any(chaos_p67_v4, chaos_p65, chaos_n67)) && id == 0 {
            return;
        }
        if id != 0 && id == crate::app::app_id() as u32 {
            if APP == 0 || name != &crate::app::LAUNCHER_ICON[..crate::app::LAUNCHER_ICON.len() - 1]
            {
                return;
            }
            OWN
        } else if PACK == 0 {
            return;
        } else if id == 69 {
            if len.is_none() {
                if original(69) != Some(src) {
                    return;
                }
                b.descriptor = true
            }
            20
        } else {
            let mut parts = name.rsplit(|&x| x == b'/');
            let file = parts.next().unwrap_or(&[]);
            let key = file.strip_suffix(b".bin").unwrap_or(file);
            #[cfg(chaos_n67)]
            let key = super::super::home::alias(key);
            let group = parts.next().unwrap_or(&[]);
            let Some(i) = STEMS.iter().position(|&s| s == key || s == group) else {
                return;
            };
            i
        }
    } else {
        #[cfg(chaos_n67)]
        let Some(i) = super::lvgl8::rule(name, RULES) else {
            return;
        };
        #[cfg(not(chaos_n67))]
        if !name.starts_with(b"/resource/") {
            return;
        }
        #[cfg(not(chaos_n67))]
        let Some(i) = RULES.iter().position(|&(s, _)| s == name) else {
            return;
        };
        STEMS.len() + i
    };
    let mut out = [0; 96];
    let poster = path(PACK, index, false, &mut out);
    if index != OWN {
        if CACHE[index] == 0 {
            CACHE[index] = if static_image(poster, animated(index)).is_ok() {
                1
            } else {
                -1
            }
        }
        if CACHE[index] != 1 {
            return;
        }
    }
    if !home::listen(obj, gone, if cfg!(chaos_n67) { 35 } else { 36 }) {
        return;
    }
    play::release(VIEWS[n].player);
    #[cfg(chaos_n67)]
    super::lvgl8::release(VIEWS[n].converted);
    b.obj = obj;
    b.index = index;
    b.source = src;
    VIEWS[n] = b;
    if index != OWN || APP != 1 {
        #[cfg(chaos_n67)]
        {
            let Ok(image) = super::lvgl8::convert(poster) else {
                home::unlisten(obj, gone);
                VIEWS[n] = EMPTY;
                return;
            };
            VIEWS[n].converted = image;
            platform::lv_image_set_src(obj as _, image as _);
        }
        #[cfg(not(chaos_n67))]
        platform::lv_image_set_src(obj as _, poster.as_ptr().cast());
        if VIEWS[n].obj != 0 {
            VIEWS[n].source = home::notice_source(obj).unwrap_or(0)
        }
    }
}
unsafe fn walk(obj: u32, depth: u8, budget: &mut u32) {
    if obj == 0 || *budget == 0 {
        return;
    }
    *budget -= 1;
    if home::notice_source(obj).is_some() {
        attach(obj, false);
        return;
    }
    if depth == 0 {
        return;
    }
    for i in 0..home::count(obj) {
        if *budget == 0 {
            break;
        }
        walk(home::child(obj, i), depth - 1, budget);
    }
}
unsafe extern "C" fn paint(_timer: *mut c_void) {
    if super::super::power() != 2 || !home::stable() {
        return;
    }
    #[cfg(not(any(chaos_p67_v4, chaos_p65, chaos_n67)))]
    if word(S.launcher_snapshot_slot as u32, 0) != 0 {
        return;
    }
    let root = super::super::launcher_root() as u32;
    if root == 0 || home::rect(root).1 != 0 {
        return;
    }
    let grid = word(S.launcher_grid_slot as u32, 0);
    let now = platform::motion_milliseconds().unwrap_or(0);
    let mut count = 0;
    for _ in 0..LIMIT {
        let i = CURSOR;
        CURSOR = (i + 1) % LIMIT;
        let b = VIEWS[i];
        if b.obj == 0
            || b.broken
            || !animated(b.index)
            || word(b.obj, 4) != grid
            || home::notice_source(b.obj) != Some(b.source)
        {
            continue;
        }
        let (x, y, w, h) = home::rect(b.obj);
        if home::flags(b.obj) & 1 != 0
            || word(b.obj, if cfg!(chaos_n67) { 32 } else { 48 }) & 0x60 != 0
            || x >= crate::ui::SCREEN_W
            || y >= crate::ui::SCREEN_H
            || x.saturating_add(w) <= 0
            || y.saturating_add(h) <= 0
        {
            continue;
        }
        let mut buf = [0; 96];
        match play::next(
            &mut VIEWS[i].player,
            path(PACK, b.index, true, &mut buf),
            now,
        ) {
            Ok(Some(src)) => {
                VIEWS[i].source = src;
                platform::lv_image_set_src(b.obj as _, src as _);
                count += 1;
                if count >= 4 {
                    break;
                }
            }
            Err(_) => VIEWS[i].broken = true,
            Ok(None) => (),
        }
    }
}
pub(super) unsafe fn retire(slot: u8) {
    RETIRING |= 1 << (slot - 1)
}
unsafe fn cleanup(slot: u8) -> bool {
    let mut dir = [0; 96];
    let folder = storage::path(1, slot, b".remove", &mut dir);
    let entry = match directory::first_directory_entry(folder) {
        Ok(Some(entry)) => entry,
        Ok(None) => {
            directory::remove_empty_directory(folder);
            return false;
        }
        Err(_) => return false,
    };
    let Some(name) = entry.name_bytes() else {
        return false;
    };
    let Some(base) = name.strip_suffix(b".bin") else {
        return false;
    };
    if base != b"animations"
        && !STEMS.contains(&base.strip_suffix(b"_anim").unwrap_or(base))
        && !RULES.iter().any(|&(_, s)| s == base)
    {
        return false;
    }
    let mut file = [0; 128];
    let n = folder.len() - 1;
    file[..n].copy_from_slice(&folder[..n]);
    file[n] = b'/';
    file[n + 1..n + 1 + name.len()].copy_from_slice(name);
    platform::native_modules::unlink_if_present(&file[..n + 2 + name.len()])
}
pub(super) unsafe fn maintenance(_now: u32) {
    for _ in 0..4 {
        if RETIRING == 0 {
            break;
        }
        let bit = RETIRING.trailing_zeros();
        if !cleanup(bit as u8 + 1) {
            RETIRING &= !(1 << bit)
        }
    }
    for i in 0..LIMIT {
        #[cfg(chaos_n67)]
        if VIEWS[i].obj == 0 && VIEWS[i].converted != 0 {
            super::lvgl8::release(VIEWS[i].converted);
            VIEWS[i].converted = 0;
        }
        if VIEWS[i].obj == 0 && !VIEWS[i].player.is_null() {
            play::release(VIEWS[i].player);
            VIEWS[i] = EMPTY
        }
    }
    if PACK == 0 && APP == 0 || super::super::power() != 2 || !home::stable() {
        return;
    }
    if !super::super::launcher_root().is_null() {
        let grid = word(S.launcher_grid_slot as u32, 0);
        for i in 0..home::count(grid) {
            attach(home::child(grid, i), true)
        }
    }
    if PACK != 0 {
        // Settings, calendar and transit-card pages are not children of
        // the control centre. Only walk the live page, never a cached root.
        let front = platform::p67_transitions::foreground_resource_root();
        if front != 0 {
            walk(front, 8, &mut 256);
        } else {
            for root in home::roots().into_iter().skip(1) {
                walk(root, 6, &mut 180)
            }
        }
    }
}
