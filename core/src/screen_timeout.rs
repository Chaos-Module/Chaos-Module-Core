//! Read configured screen timeout, without applying or persisting any setting.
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
