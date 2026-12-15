//! Target-specific 180-degree display rotation, including native input mapping.
use crate::generated_symbols::SYMBOLS;
use core::ffi::c_void;
#[cfg(chaos_lvgl8)]
use core::ptr;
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
        // The Lua handler is not a C display setter. Reproduce the verified
        // 0/180 display update without entering Lua with a display pointer.
        let driver=disp.cast::<*mut u8>().read();if driver.is_null() {return -19;}
        let flags=driver.add(16);
        flags.write_volatile((flags.read_volatile()&!0x30)|((enabled as u8)*2<<4));
        let bytes=disp.cast::<u8>();
        ptr::write_bytes(bytes.add(0x34),0,0x120);
        bytes.add(0x154).cast::<u16>().write(0);
        let invalidate:unsafe extern "C" fn(*mut c_void)=core::mem::transmute(SYMBOLS.display_obj_invalidate);
        for offset in [0x10,0x14,0x18,0x1c] {
            let object=bytes.add(offset).cast::<*mut c_void>().read();
            if !object.is_null() {invalidate(object);}
        }
        // AP C46C7F8..800 dispatches drv_update_cb(drv). This applies the
        // orientation to the display pipeline in addition to input mapping.
        let update=driver.add(0x44).cast::<usize>().read();
        if update!=0 {
            let update:unsafe extern "C" fn(*mut u8)=core::mem::transmute(update);
            update(driver);
        }
    }
    if get()==enabled as i32 {0}else{-5}
}
