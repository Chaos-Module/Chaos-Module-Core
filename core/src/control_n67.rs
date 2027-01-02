//! N67 staged bootstrap/control boundary. NSH loads code; Lua/UI registers pages.
use core::{ffi::c_void, ptr, sync::atomic::{AtomicBool,AtomicI32,Ordering}};
use crate::{app,platform,generated_symbols::SYMBOLS};
const PATH:&[u8]=b"/dev/chaos_core\0";
static LOADED:AtomicBool=AtomicBool::new(false);
static REGISTERING:AtomicBool=AtomicBool::new(false);
static RESULT:AtomicI32=AtomicI32::new(-1);
#[repr(C)]
struct FileOperations {
    open:Option<extern "C" fn(*mut c_void)->i32>,
    close:Option<extern "C" fn(*mut c_void)->i32>,
    read:Option<extern "C" fn(*mut c_void,*mut u8,u32)->i32>,
    write:Option<extern "C" fn(*mut c_void,*const u8,u32)->i32>,
    remaining:[usize;8],
}
extern "C" fn open(_file:*mut c_void)->i32 {0}
extern "C" fn close(_file:*mut c_void)->i32 {0}
extern "C" fn read(_file:*mut c_void,output:*mut u8,capacity:u32)->i32 {
    if output.is_null() || capacity<12 {return -22;}
    let mut status=[0u8;12];status[..4].copy_from_slice(b"CHN1");
    status[4..8].copy_from_slice(&RESULT.load(Ordering::Acquire).to_le_bytes());
    status[8]=app::registered() as u8;
    unsafe{ptr::copy_nonoverlapping(status.as_ptr(),output,12);}12
}
extern "C" fn write(_file:*mut c_void,input:*const u8,length:u32)->i32 {
    if input.is_null() || length!=1 || unsafe{*input}!=b'R' {return -22;}
    if app::registered() {return 1;}
    if REGISTERING.swap(true,Ordering::AcqRel) {return -16;}
    // Device-node writes are synchronous. This command is sent only by the
    // watchface's Lua/UI callback after the staged NSH operation has returned.
    #[cfg(all(feature="cube-intake", chaos_target_generated))]
    crate::cube_intake::restore_agreement();
    let result=app::register();
    if result==0 {unsafe{crate::schedule_settings_entry();}
        crate::touch_palm::restore();
        #[cfg(feature="p2-probe")] unsafe{crate::p2_probe::start();}
        // The page may mount synchronously, before the worker has picked
        // its startup batch. Arm first, never on a later launcher resume.
        #[cfg(all(feature="cube-intake", chaos_target_generated))]
        crate::cube_intake::arm_initialization();
        #[cfg(feature="cube-intake")] crate::cube_intake::start();
        #[cfg(all(feature="cube-intake", chaos_target_generated))]
        crate::enter_chaos_if_published();
    }
    RESULT.store(result,Ordering::Release);
    REGISTERING.store(false,Ordering::Release);
    if result==0 {1}else{result}
}
static OPERATIONS:FileOperations=FileOperations {
    open:Some(open),close:Some(close),read:Some(read),write:Some(write),remaining:[0;8],
};
#[cfg(target_pointer_width="32")]
const _:()={
    assert!(core::mem::size_of::<FileOperations>()==48);
    assert!(core::mem::offset_of!(FileOperations,read)==8);
    assert!(core::mem::offset_of!(FileOperations,write)==12);
};

/// Called once by the exact-target staged loader. Must never touch LVGL here.
#[no_mangle]
pub extern "C" fn chaos_n67_load()->i32 {
    if !platform::identity::boot_target_matches() {return -101;}
    if LOADED.load(Ordering::Acquire) {return -17;}
    let register:unsafe extern "C" fn(*const u8,*const FileOperations,*mut c_void)->i32=
        unsafe{core::mem::transmute(SYMBOLS.register_driver)};
    let result=unsafe{register(PATH.as_ptr(),&OPERATIONS,ptr::null_mut())};
    if result!=0 {return result;}
    #[cfg(feature = "p2-probe")]
    chaos_module_resource_monitor::chaos_module_init();
    LOADED.store(true,Ordering::Release);0
}
