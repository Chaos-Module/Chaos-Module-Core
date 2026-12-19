//! Configured screen timeout through the exact target's native service.
//! Temporary session leases are intentionally not read as user preferences.

pub(crate) fn get_ms() -> i32 {
    #[cfg(chaos_target_generated)]
    {
        let value = unsafe {
            (crate::generated_symbols::SYMBOLS.screen_dimmer_timeout_ms as *const i32)
                .read_volatile()
        };
        return if value > 0 { value } else { -19 };
    }
    #[cfg(not(chaos_target_generated))]
    { -19 }
}

pub(crate) fn set_ms(milliseconds:u32)->i32 {
    if milliseconds==0 || milliseconds>i32::MAX as u32 {return -22;}
    #[cfg(chaos_target_generated)]
    {
        if get_ms()<0 {return -19;}
        let set:unsafe extern "C" fn(u32)=unsafe {core::mem::transmute(
            crate::generated_symbols::SYMBOLS.screen_dimmer_timeout_set)};
        unsafe {set(milliseconds);}
        return if get_ms()==milliseconds as i32 {0}else{-5};
    }
    #[cfg(not(chaos_target_generated))]
    {-19}
}

#[cfg(chaos_application_service)]
pub(crate) mod transfer;
