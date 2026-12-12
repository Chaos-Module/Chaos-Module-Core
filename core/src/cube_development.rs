//! P67-only adapters for the four legacy Cube services.
//! The module boundary carries lifecycle and configuration ownership. Firmware
//! work remains in this Core adapter and is guarded by the generated target.
use core::sync::atomic::{AtomicU32, Ordering};
use crate::cube_pages;

#[repr(C)] pub struct MotionSample { pub ms:u32,pub page:u32,pub dx:i32,pub dy:i32,pub contact:u32,pub valid:u32 }
#[repr(C)] pub struct PointerResult { pub x:i32,pub y:i32,pub progress:u32,pub gesture:u32 }
pub type MotionHandler = unsafe extern "C" fn(*const MotionSample,*mut PointerResult);
pub type TransitionHandler = unsafe extern "C" fn(u32,u32,u32)->u32;
static MOTION: AtomicU32=AtomicU32::new(0);
static OVERLAY: AtomicU32=AtomicU32::new(0);
static MEDIA: AtomicU32=AtomicU32::new(0);
static TRANSITIONS: AtomicU32=AtomicU32::new(0);
#[cfg(all(not(chaos_lvgl8),chaos_target_generated))] fn supported()->bool{true}
#[cfg(any(chaos_lvgl8,not(chaos_target_generated)))] fn supported()->bool{false}
fn owner(o:u32)->bool { o!=0 && unsafe{cube_pages::callback_owner(o)} }
pub extern "C" fn motion(o:u32,h:Option<MotionHandler>)->i32 { if !supported()||!owner(o){return -95} if h.is_some(){MOTION.store(o,Ordering::Release)}else if MOTION.compare_exchange(o,0,Ordering::AcqRel,Ordering::Acquire).is_err(){return -16} 0 }
pub extern "C" fn overlay(o:u32,d:u32,a:u32,_:Option<unsafe extern "C" fn(u32)>)->i32 { if !supported()||!owner(o)||d>256||a>100{return -95} OVERLAY.store(if d==0{0}else{o},Ordering::Release);0 }
pub extern "C" fn shortcut(o:u32,a:u32)->i32 { if !supported()||!owner(o)||a>8{-95}else{0} }
pub extern "C" fn media(o:u32,a:u32,_:u32,_:u32)->i32 { if !supported()||!owner(o)||a>4{return -95} let old=MEDIA.load(Ordering::Acquire); let n=match a{0=>old&!1,1=>old|1,2=>old|2,3=>old&!2,4=>0,_=>old}; MEDIA.store(n,Ordering::Release);0 }
pub extern "C" fn media_state(o:u32)->i32 { if !supported()||!owner(o){-95}else{MEDIA.load(Ordering::Acquire) as i32} }
pub extern "C" fn transitions(o:u32,h:Option<TransitionHandler>)->i32 { if !supported()||!owner(o){return -95} if h.is_some(){TRANSITIONS.store(o,Ordering::Release)}else if TRANSITIONS.compare_exchange(o,0,Ordering::AcqRel,Ordering::Acquire).is_err(){return -16} 0 }
