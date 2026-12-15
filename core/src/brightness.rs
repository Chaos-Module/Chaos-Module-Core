//! Target brightness service. Exact firmware bindings live in the target layer.
//! All callers are scoped to the native UI owner by the Cube host bridge.

#[cfg(chaos_target_generated)]
use crate::generated_symbols::SYMBOLS;

#[cfg(chaos_target_generated)]
fn ready() -> bool {
    unsafe { (SYMBOLS.brightness_state as *const i32).add(7).read_volatile() >= 0 }
}

/// Firmware target luminance in nit units, not an optical measurement.
pub(crate) fn get() -> i32 {
    #[cfg(chaos_target_generated)]
    if ready() {
        let value = unsafe { (SYMBOLS.brightness_state as *const u32).add(4).read_volatile() };
        return i32::try_from(value).unwrap_or(-5);
    }
    -19
}

/// Bounded native nit scale; preset selection belongs to the business module.
pub(crate) fn set(nit: u32) -> i32 {
    if !(1..=1200).contains(&nit) { return -22; }
    #[cfg(chaos_target_generated)]
    if ready() {
        unsafe { apply(nit); }
        return 0;
    }
    -19
}

pub(crate) fn get_auto() -> i32 {
    #[cfg(chaos_target_generated)]
    if ready() {
        let value = unsafe { (SYMBOLS.brightness_state as *const u8).add(4).read_volatile() };
        return if value <= 1 { i32::from(value) } else { -5 };
    }
    -19
}

pub(crate) fn set_auto(enabled: u32) -> i32 {
    if enabled > 1 { return -22; }
    #[cfg(chaos_target_generated)]
    if ready() {
        let target = get();
        unsafe {
            let set: unsafe extern "C" fn(u32) = core::mem::transmute(SYMBOLS.brightness_auto_set);
            set(enabled);
            // Native auto-off can fall back to a zero/stale manual value.
            // Preserve the current target before the next transition runs.
            if enabled == 0 && target > 0 { apply(target as u32); }
        }
        return if get_auto() == enabled as i32 { 0 } else { -5 };
    }
    -19
}

#[cfg(chaos_target_generated)]
unsafe fn apply(nit: u32) {
    #[cfg(chaos_p67_v4)]
    {
        let set: unsafe extern "C" fn(u32, u32) = core::mem::transmute(SYMBOLS.brightness_apply);
        let mode = (SYMBOLS.brightness_state as *const u8).add(0x18).read_volatile();
        set(nit, u32::from(mode));
    }
    #[cfg(not(chaos_p67_v4))]
    let apply: unsafe extern "C" fn(u32) = core::mem::transmute(SYMBOLS.brightness_apply);
    #[cfg(not(chaos_p67_v4))]
    apply(nit);
}
