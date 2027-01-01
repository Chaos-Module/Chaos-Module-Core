//! Target-selected adapters for Cube visual and media services.
//! The module boundary carries lifecycle and configuration ownership. Firmware
//! work remains in this Core adapter and is guarded by the generated target.
use crate::platform;

#[repr(C)] #[derive(Default)] pub struct MotionSample { pub ms:u32,pub page:u32,pub dx:i32,pub dy:i32,pub contact:u32,pub valid:u32,pub raw:[u32;5],pub flipped:u32 }
#[repr(C)] #[derive(Clone,Copy,Default)] pub struct PointerResult { pub x:i32,pub y:i32,pub progress:u32,pub gesture:u32,pub raw_x:i32,pub raw_y:i32,pub direct:u32,pub down:u32,pub reset:u32 }
pub type MotionHandler = unsafe extern "C" fn(*const MotionSample,*mut PointerResult);
pub type TransitionHandler = unsafe extern "C" fn(u32,u32,u32)->u32;

#[cfg(any(chaos_surface_services, chaos_p65))] fn supported()->bool{true}
#[cfg(not(any(chaos_surface_services, chaos_p65)))] fn supported()->bool{false}
fn transition_owner(o:u32)->bool { unsafe { crate::cube_runtime::live_owner(o) } }

#[cfg(any(chaos_surface_services, chaos_p65))]
mod gyro;
#[cfg(any(chaos_surface_services, chaos_p65))]
mod pointer;
#[cfg(any(chaos_surface_services, chaos_p65))]
pub use pointer::motion;
#[cfg(any(chaos_surface_services, chaos_p65))]
pub(crate) use pointer::maintain as maintain_pointer;
#[cfg(not(any(chaos_surface_services, chaos_p65)))]
pub extern "C" fn motion(_:u32,_:Option<MotionHandler>)->i32{-95}
#[cfg(any(chaos_surface_services, chaos_p65))]
pub(crate) mod dot;
#[cfg(any(chaos_surface_services, chaos_p65))]
pub(crate) mod background;
#[cfg(chaos_n67)]
pub(crate) use platform::watch_display::scene as background;
#[cfg(any(chaos_surface_services, chaos_p65))]
pub use dot::{overlay,shortcut};
#[cfg(not(any(chaos_surface_services, chaos_p65)))]
pub extern "C" fn overlay(_:u32,_:u32,_:u32,_:Option<unsafe extern "C" fn(u32)>)->i32{-95}
#[cfg(not(any(chaos_surface_services, chaos_p65)))]
pub extern "C" fn shortcut(_:u32,_:u32)->i32{-95}
#[cfg(any(chaos_surface_services, chaos_p65))]
pub(crate) mod capture;
#[cfg(any(chaos_surface_services, chaos_p65))]
pub use capture::{media, media_state};
#[cfg(not(any(chaos_surface_services, chaos_p65)))]
pub extern "C" fn media(_:u32,_:u32,_:u32,_:u32)->i32{-95}
#[cfg(not(any(chaos_surface_services, chaos_p65)))]
pub extern "C" fn media_state(_:u32)->i32{-95}

pub extern "C" fn transitions(o:u32,h:Option<TransitionHandler>)->i32 {
    if !supported() || !transition_owner(o) { return -95; }
    #[cfg(any(chaos_surface_services, chaos_p65))]
    unsafe {
        if h.is_some_and(|f| !crate::cube_runtime::valid_handler(o, f as usize)) {return -13;}
        return platform::p67_transitions::configure(o,h);
    }
    #[cfg(not(any(chaos_surface_services, chaos_p65)))]
    { let _=(o,h); -95 }
}
