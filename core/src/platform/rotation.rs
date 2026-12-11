//! Target-specific 180-degree display rotation, including native input mapping.
use crate::generated_symbols::SYMBOLS;
use core::{ffi::c_void,ptr};
#[cfg(not(chaos_lvgl8))]
unsafe fn display()->*mut c_void {
    let get:unsafe extern "C" fn()->*mut c_void=core::mem::transmute(SYMBOLS.display_get_default);get()
}
#[cfg(chaos_lvgl8)]
unsafe fn display()->*mut c_void {(SYMBOLS.display_default_slot as *const *mut c_void).read_volatile()}
pub unsafe fn get()->i32 {
    let display=display();if display.is_null() {return -19;}
    #[cfg(not(chaos_lvgl8))] {
        let get:unsafe extern "C" fn(*mut c_void)->u32=core::mem::transmute(SYMBOLS.display_get_rotation);
        match get(display) {0=>0,2=>1,_=>-95}
    }
    #[cfg(chaos_lvgl8)] {
        let driver=display.cast::<*mut u8>().read();if driver.is_null() {return -19;}
        match (driver.add(16).read_volatile()>>4)&3 {0=>0,2=>1,_=>-95}
    }
}
pub unsafe fn set(enabled:u32)->i32 {
    if enabled>1 {return -22;}
    let disp=display();if disp.is_null() {return -19;}
    if get()<0 {return -95;}
    #[cfg(not(chaos_lvgl8))] {
        let set:unsafe extern "C" fn(*mut c_void,u32)=core::mem::transmute(SYMBOLS.display_set_rotation);
        set(disp,enabled*2);
    }
    #[cfg(chaos_lvgl8)] {
        // 9p's verified native display setter updates the panel path and the
        // driver rotation bits together. The argument is the default-display
        // slot used by the firmware's Lua binding, rather than the display
        // object itself. This keeps the visible frame and touch mapping in
        // the same rotation state.
        let set:unsafe extern "C" fn(*mut c_void,u32)=core::mem::transmute(SYMBOLS.display_set_rotation_native);
        set(SYMBOLS.display_default_slot as *mut c_void,enabled*2);
        let bytes=disp.cast::<u8>();
        ptr::write_bytes(bytes.add(0x34),0,0x120);bytes.add(0x154).cast::<u16>().write(0);
        let invalidate:unsafe extern "C" fn(*mut c_void)=core::mem::transmute(SYMBOLS.display_obj_invalidate);
        for offset in [0x10,0x14,0x18,0x1c] {
            let object=bytes.add(offset).cast::<*mut c_void>().read();
            if !object.is_null() {invalidate(object);}
        }
    }
    if get()==enabled as i32 {0}else{-5}
}
