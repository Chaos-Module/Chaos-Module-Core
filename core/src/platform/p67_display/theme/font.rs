//! P67 3.101.043 type manager, UI task only. Layout evidence from the original
//! Chaos b2dcd6b9 font_apply/font_hot reports and the exact Vela AP.
//! Keep native records untouched. A wrapper always retains its own fallback,
//! owner and record. Restore from that live record before releasing a family.
use super::{valid, word, S};
use core::{ffi::c_void, mem::transmute, ptr};
const CAP: usize = 113;
const DESCRIPTOR: u32 = if cfg!(chaos_n67) { 16 } else { 24 };
const RECORD: u32 = DESCRIPTOR + 12;
type Body = [u32; (DESCRIPTOR / 4 + 1) as usize];
static mut FACES: [u32; CAP] = [0; CAP];
static mut FAMILY: [u8; 16] = *b"ChaosUI-0000000\0";
static mut GEN: u32 = 0;
static mut SLOT: u8 = 0;
static mut TIMER: *mut c_void = ptr::null_mut();

// Only the custom family needs frame-rate discovery. Keep file I/O, theme
// settings and icon maintenance on the slow UI queue.
unsafe extern "C" fn on_frame(timer: *mut c_void) {
    if timer != TIMER
        || SLOT == 0
        || super::super::power() != 2
        || crate::platform::p67_transitions::foreground_resource_root() == 0
        || !super::super::frame_idle()
    {
        return;
    }
    let _ = tick();
}
static mut REPAINT: bool = false;

unsafe fn repaint() {
    if !REPAINT {
        return;
    }
    // A quick app may already have drawn its labels before the face was
    // available. Re-resolve the mounted view after a busy frame.
    let root = crate::platform::p67_transitions::foreground_resource_root();
    // A quick-app page may create its faces before it mounts the root.
    if root != 0 && super::super::frame_idle() {
        REPAINT = false;
        super::super::home::invalidate(root);
    }
}

unsafe fn manager() -> Result<u32, i32> {
    let fm = word(S.type_manager as u32, 0);
    if !valid(fm, 32) {
        return Err(-11);
    }
    let pm = if cfg!(chaos_n67) { fm } else { word(fm, 28) };
    if !valid(pm, 36) || word(pm, 0) != 48 || word(pm, 12) != RECORD + 4 || word(pm, 24) != 8 {
        return Err(-11);
    }
    Ok(pm)
}
unsafe fn visit(pm: u32, mut each: impl FnMut(u32, u32, u32, usize)) -> Result<(), i32> {
    let mut p = word(pm, 16);
    for _ in 0..4096 {
        if p == 0 {
            return Ok(());
        }
        if !valid(p, 48) {
            return Err(-22);
        }
        let r = word(p, RECORD);
        if valid(r, 48) {
            let face = word(r, 0);
            let size = (word(r, 8) & 65535) as usize;
            if (8..=120).contains(&size) && valid(face, 36) {
                each(p, r, face, size - 8);
            }
        }
        p = word(p, RECORD + 8);
    }
    Err(-22)
}
unsafe fn ft(face: u32) -> bool {
    let d = word(face, DESCRIPTOR);
    valid(d, 36) && face == d + 4 && word(d, 0) == 0x5f5f4654 && word(face, 12) != 0
}
unsafe fn family(r: u32) -> bool {
    let n = word(r, 4);
    if n != r + 12 {
        return false;
    }
    let name = core::slice::from_raw_parts(n as *const u8, 32);
    name.starts_with(b"MiSans") && !name.windows(5).any(|s| s == b"Sport")
}
unsafe fn body(p: u32) -> Body {
    ptr::read_volatile(p as *const Body)
}
unsafe fn put(p: u32, data: Body) {
    ptr::write_volatile(p as *mut Body, data)
}
pub(super) unsafe fn release() -> Result<(), i32> {
    if SLOT == 0 {
        return Ok(());
    }
    let pm = manager()?;
    let mut busy = false;
    visit(pm, |p, _, base, i| {
        let ours = FACES[i];
        if ours != 0 && p != ours && word(p, DESCRIPTOR) == word(ours, DESCRIPTOR) {
            if ft(base) && body(p) == body(ours) {
                put(p, body(base))
            } else {
                busy = true
            }
        }
    })?;
    if busy {
        return Err(-16);
    }
    let close: unsafe extern "C" fn(u32) = transmute(S.type_close);
    for v in &mut *ptr::addr_of_mut!(FACES) {
        if *v != 0 {
            close(*v);
            *v = 0;
        }
    }
    REPAINT = false;
    SLOT = 0;
    if !TIMER.is_null() {
        crate::platform::lv_timer_del(TIMER);
        TIMER = ptr::null_mut();
    }
    Ok(())
}
pub(super) unsafe fn start(slot: u8, path: &[u8]) -> Result<(), i32> {
    if slot == 0 {
        return release();
    }
    super::sfnt::check(path)?;
    manager()?;
    release()?;
    GEN = GEN.wrapping_add(1);
    for i in 0..7 {
        FAMILY[14 - i] = b'0' + ((GEN / 10u32.pow(i as u32)) % 10) as u8;
    }
    let register: unsafe extern "C" fn(*const u8, *const u8) = transmute(S.type_register);
    register(ptr::addr_of!(FAMILY).cast(), path.as_ptr());
    SLOT = slot;
    // Allocation failure leaves the ordinary maintenance tick in place.
    TIMER = crate::platform::lv_timer_create(on_frame, 16, ptr::null_mut());
    Ok(())
}
unsafe fn apply(p: u32, base: u32, ours: u32) -> bool {
    let current = body(p);
    let replacement = body(ours);
    if current == replacement {
        return true;
    }
    if current != body(base) {
        return false;
    }
    put(p, replacement);
    REPAINT = true;
    true
}

pub(super) unsafe fn tick() -> Result<bool, i32> {
    if SLOT == 0 {
        return Ok(true);
    }
    repaint();
    let pm = manager()?;
    let mut need = [false; CAP];
    let mut missing = false;
    let mut found = false;
    let mut complete = true;
    visit(pm, |p, r, base, i| {
        if family(r) && ft(base) {
            found = true;
            if FACES[i] == 0 {
                missing = true;
                need[i] = true;
            } else {
                complete &= apply(p, base, FACES[i]);
            }
        }
    })?;
    if !found {
        return Err(-11);
    }
    if !missing {
        repaint();
        return Ok(complete);
    }
    #[cfg(chaos_n67)]
    let factory = S.lvx_font_create;
    #[cfg(not(chaos_n67))]
    let factory = S.type_open;
    let open: unsafe extern "C" fn(*const u8, u32, u32) -> u32 = transmute(factory);
    for (i, &required) in need.iter().enumerate() {
        if !required || FACES[i] != 0 {
            continue;
        }
        let p = open(ptr::addr_of!(FAMILY).cast(), i as u32 + 8, 0);
        if !valid(p, 40) {
            return Err(-22);
        }
        let r = word(p, RECORD);
        if !valid(r, 48)
            || !valid(word(r, 0), 36)
            || !ft(word(r, 0))
            || word(r, 8) & 65535 != i as u32 + 8
            || word(r, 4) != r + 12
            || core::slice::from_raw_parts((r + 12) as *const u8, 16) != &*ptr::addr_of!(FAMILY)
            || body(p) != body(word(r, 0))
        {
            return Err(-22);
        }
        FACES[i] = p;
    }
    // Font creation can change the list. Walk it again after the last factory call.
    let mut applied = false;
    complete = true;
    visit(pm, |p, r, base, i| {
        if family(r) && ft(base) {
            let ours = FACES[i];
            complete &= ours != 0 && apply(p, base, ours);
            applied = true;
        }
    })?;
    repaint();
    Ok(applied && complete)
}
