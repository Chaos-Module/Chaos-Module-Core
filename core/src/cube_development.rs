//! P67-only adapters for the four legacy Cube services.
//! The module boundary carries lifecycle and configuration ownership. Firmware
//! work remains in this Core adapter and is guarded by the generated target.
use crate::platform;

#[repr(C)] #[derive(Default)] pub struct MotionSample { pub ms:u32,pub page:u32,pub dx:i32,pub dy:i32,pub contact:u32,pub valid:u32,pub raw:[u32;5],pub flipped:u32 }
#[repr(C)] #[derive(Clone,Copy,Default)] pub struct PointerResult { pub x:i32,pub y:i32,pub progress:u32,pub gesture:u32,pub raw_x:i32,pub raw_y:i32,pub direct:u32,pub down:u32,pub reset:u32 }
pub type MotionHandler = unsafe extern "C" fn(*const MotionSample,*mut PointerResult);
pub type TransitionHandler = unsafe extern "C" fn(u32,u32,u32)->u32;

#[cfg(all(not(chaos_lvgl8),chaos_target_generated))] fn supported()->bool{true}
#[cfg(any(chaos_lvgl8,not(chaos_target_generated)))] fn supported()->bool{false}
fn transition_owner(o:u32)->bool { unsafe { crate::cube_runtime::live_owner(o) } }

#[cfg(all(not(chaos_lvgl8),chaos_target_generated))]
mod gyro;
#[cfg(all(not(chaos_lvgl8),chaos_target_generated))]
mod pointer;
#[cfg(all(not(chaos_lvgl8),chaos_target_generated))]
pub use pointer::motion;
#[cfg(all(not(chaos_lvgl8),chaos_target_generated))]
pub(crate) use pointer::maintain as maintain_pointer;
#[cfg(any(chaos_lvgl8,not(chaos_target_generated)))]
pub extern "C" fn motion(_:u32,_:Option<MotionHandler>)->i32{-95}
#[cfg(all(not(chaos_lvgl8),chaos_target_generated))]
pub(crate) mod dot;
#[cfg(all(not(chaos_lvgl8),chaos_target_generated))]
pub(crate) mod background;
#[cfg(all(not(chaos_lvgl8),chaos_target_generated))]
pub use dot::{overlay,shortcut};
#[cfg(any(chaos_lvgl8,not(chaos_target_generated)))]
pub extern "C" fn overlay(_:u32,_:u32,_:u32,_:Option<unsafe extern "C" fn(u32)>)->i32{-95}
#[cfg(any(chaos_lvgl8,not(chaos_target_generated)))]
pub extern "C" fn shortcut(_:u32,_:u32)->i32{-95}
#[cfg(all(not(chaos_lvgl8),chaos_target_generated))]
pub(crate) mod capture;
#[cfg(all(not(chaos_lvgl8),chaos_target_generated))]
pub use capture::{media, media_state};
#[cfg(any(chaos_lvgl8, not(chaos_target_generated)))]
pub extern "C" fn media(_:u32,_:u32,_:u32,_:u32)->i32{-95}
#[cfg(any(chaos_lvgl8, not(chaos_target_generated)))]
pub extern "C" fn media_state(_:u32)->i32{-95}

pub extern "C" fn transitions(o:u32,h:Option<TransitionHandler>)->i32 {
    if !supported() || !transition_owner(o) { return -95; }
    #[cfg(all(not(chaos_lvgl8),chaos_target_generated))]
    unsafe { return platform::p67_transitions::configure(o,h); }
    #[cfg(any(chaos_lvgl8,not(chaos_target_generated)))]
    { let _=(o,h); -95 }
}
