//! The stock preference is 0..2. A missing launcher model is not layout 0.
use crate::generated_symbols::SYMBOLS;
use core::mem::transmute;

pub(crate) unsafe fn preference() -> u32 {
    #[cfg(chaos_p67_v4)]
    {
        let model = core::ptr::read_volatile(SYMBOLS.launcher_model_slot as *const usize);
        if !super::data_range(model, 0x71) {
            return u32::MAX;
        }
    }
    let get: unsafe extern "C" fn() -> u32 = transmute(SYMBOLS.launcher_layout_get);
    get()
}

pub(crate) unsafe fn select(choice: u32) -> bool {
    if choice > 2 {
        return false;
    }
    let current = preference();
    if current == choice || current > 2 {
        return current == choice;
    }
    #[cfg(chaos_p67_v4)]
    let result = {
        let set: unsafe extern "C" fn(u32) -> u32 = transmute(SYMBOLS.launcher_layout_set);
        set(choice)
    };
    #[cfg(not(chaos_p67_v4))]
    let result = {
        let set: unsafe extern "C" fn(u32, u32) -> u32 = transmute(SYMBOLS.launcher_layout_set);
        set(choice, 1)
    };
    result == 1 && preference() == choice
}
