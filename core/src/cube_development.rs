//! P67-only adapters for the four legacy Cube services.
//! The module boundary carries lifecycle and configuration ownership. Firmware
//! work remains in this Core adapter and is guarded by the generated target.
use core::sync::atomic::{AtomicU32, Ordering};
use crate::{cube_pages, platform};
use core::ptr;

#[repr(C)] pub struct MotionSample { pub ms:u32,pub page:u32,pub dx:i32,pub dy:i32,pub contact:u32,pub valid:u32 }
#[derive(Clone,Copy)] pub struct PointerResult { pub x:i32,pub y:i32,pub progress:u32,pub gesture:u32 }
pub type MotionHandler = unsafe extern "C" fn(*const MotionSample,*mut PointerResult);
pub type TransitionHandler = unsafe extern "C" fn(u32,u32,u32)->u32;
static MOTION: AtomicU32=AtomicU32::new(0);
static OVERLAY: AtomicU32=AtomicU32::new(0);
static TRANSITIONS: AtomicU32=AtomicU32::new(0);
static mut TRANSITION_HANDLER: Option<TransitionHandler> = None;
static mut APP_TABLE: [u32;15] = [0;15];
static mut APP_TABLE_ORIGINAL: u32 = 0;
static mut APP_HOOKED: bool = false;
static mut APP_SHOW_ORIGINAL: u32 = 0;
static mut TRANSITION_OVERLAY: *mut core::ffi::c_void = core::ptr::null_mut();
static mut TRANSITION_TIMER: *mut core::ffi::c_void = core::ptr::null_mut();
static mut MOTION_FD: i32 = -1;
static mut MOTION_HANDLER: Option<MotionHandler> = None;
static mut MOTION_TIMER: *mut core::ffi::c_void = core::ptr::null_mut();
static mut MOTION_CURSOR: *mut core::ffi::c_void = core::ptr::null_mut();
static mut MOTION_INPUT: u32 = 0;
static mut MOTION_RESULT: PointerResult = PointerResult{x:168,y:240,progress:0,gesture:0};
static mut OVERLAY_ROOT: *mut core::ffi::c_void = core::ptr::null_mut();

#[derive(Clone, Copy)]
struct AppCallbacks {
    app: u32,
    create: u32,
    foreground: u32,
    hide: u32,
    destroy: u32,
}

const EMPTY_CALLBACKS: AppCallbacks = AppCallbacks {
    app: 0,
    create: 0,
    foreground: 0,
    hide: 0,
    destroy: 0,
};

static mut APP_CALLBACKS: [AppCallbacks; 32] = [EMPTY_CALLBACKS; 32];
#[cfg(all(not(chaos_lvgl8),chaos_target_generated))] fn supported()->bool{true}
#[cfg(any(chaos_lvgl8,not(chaos_target_generated)))] fn supported()->bool{false}
fn owner(o:u32)->bool { o!=0 && unsafe{cube_pages::callback_owner(o)} }
fn transition_owner(o:u32)->bool { unsafe { crate::cube_runtime::live_owner(o) } }
unsafe extern "C" fn motion_read(input:u32,data:*mut u8) {
    if input==0 || data.is_null() || MOTION_INPUT!=input{return;}
    core::ptr::write_bytes(data,0,20);
    let x=MOTION_RESULT.x.to_le_bytes();let y=MOTION_RESULT.y.to_le_bytes();
    core::ptr::copy_nonoverlapping(x.as_ptr(),data,4);core::ptr::copy_nonoverlapping(y.as_ptr(),data.add(4),4);
    *data.add(16)=if MOTION_RESULT.gesture==1{1}else{0};*data.add(18)=0;*data.add(19)=0;
}
unsafe fn motion_input_create()->u32 {
    let create:unsafe extern "C" fn()->u32=core::mem::transmute(0x0CAC0C91usize);let input=create();if input==0{return 0;}
    let set_type:unsafe extern "C" fn(u32,u32)=core::mem::transmute(0x1C050799usize);let set_read:unsafe extern "C" fn(u32,u32)=core::mem::transmute(0x1C0507B1usize);set_type(input,1);set_read(input,motion_read as *const () as u32);MOTION_INPUT=input;input
}
unsafe fn motion_input_delete(){if MOTION_INPUT!=0{let reset:unsafe extern "C" fn(u32,u32)=core::mem::transmute(0x0C587DC9usize);let delete:unsafe extern "C" fn(u32)=core::mem::transmute(0x1C0506D5usize);reset(MOTION_INPUT,0);delete(MOTION_INPUT);MOTION_INPUT=0;}}
unsafe extern "C" fn motion_tick(_timer:*mut core::ffi::c_void) {
    if MOTION_FD < 0 { return; }
    let mut event=[0u8;24]; let n=platform::fs_read(MOTION_FD,event.as_mut_ptr().cast(),24); if n!=24{return;}
    let now=platform::motion_milliseconds().unwrap_or(0); let dx=i32::from_le_bytes([event[8],event[9],event[10],event[11]]); let dy=i32::from_le_bytes([event[12],event[13],event[14],event[15]]);
    if let Some(handler)=MOTION_HANDLER { let sample=MotionSample{ms:now,page:0,dx,dy,contact:0,valid:1};let mut result=PointerResult{x:168,y:240,progress:0,gesture:0};handler(&sample,&mut result);MOTION_RESULT=result;
        if !MOTION_CURSOR.is_null() { platform::lvx_object_align(MOTION_CURSOR,platform::LV_ALIGN_TOP_LEFT,result.x-24,result.y-24); }
    }
}
pub extern "C" fn motion(o:u32,h:Option<MotionHandler>)->i32 { if !supported()||!owner(o){return -95} unsafe { if let Some(handler)=h { if MOTION_FD<0 { MOTION_FD=platform::fs_open(b"/dev/uorb/sensor_gyro0\0".as_ptr(),platform::O_RDONLY|0x40,0); if MOTION_FD<0{return -5;} let f:unsafe extern "C" fn(i32,u32,usize)->i32=core::mem::transmute(crate::generated_symbols::SYMBOLS.nuttx_ioctl); if f(MOTION_FD,0x0A81,20000)<0{return -5;} MOTION_HANDLER=Some(handler); if motion_input_create()==0{return -5;}
            let display:unsafe extern "C" fn()->*mut core::ffi::c_void=core::mem::transmute(0x1C02F869usize);
            let system:unsafe extern "C" fn(*mut core::ffi::c_void)->*mut core::ffi::c_void=core::mem::transmute(0x0C588DC9usize);
            let layer=system(display()); if !layer.is_null(){ MOTION_CURSOR=platform::object_create(layer); if !MOTION_CURSOR.is_null(){platform::lvx_object_set_size(MOTION_CURSOR,48,48);platform::lvx_object_add_flag(MOTION_CURSOR,1<<18);platform::lv_obj_set_style_bg_color(MOTION_CURSOR,0x32D583,0);platform::lv_obj_set_style_bg_opa(MOTION_CURSOR,220,0);platform::lv_obj_set_style_radius(MOTION_CURSOR,24,0);platform::lvx_object_align(MOTION_CURSOR,platform::LV_ALIGN_TOP_LEFT,144,216);} }
            MOTION_TIMER=platform::lv_timer_create(motion_tick,20,ptr::null_mut()); if MOTION_TIMER.is_null(){return -12;} } MOTION.store(o,Ordering::Release); } else { if MOTION_TIMER.is_null(){return -16;} platform::lv_timer_del(MOTION_TIMER);MOTION_TIMER=ptr::null_mut(); motion_input_delete(); if !MOTION_CURSOR.is_null(){platform::lvx_object_delete(MOTION_CURSOR);MOTION_CURSOR=ptr::null_mut();} if MOTION_FD>=0{platform::fs_close(MOTION_FD);MOTION_FD=-1;} MOTION_HANDLER=None; if MOTION.compare_exchange(o,0,Ordering::AcqRel,Ordering::Acquire).is_err(){return -16;} } } 0 }
pub extern "C" fn overlay(o:u32,d:u32,a:u32,_:Option<unsafe extern "C" fn(u32)>)->i32 {
    if !supported()||!owner(o)||d>256||a>100{return -95}
    unsafe {
        if d==0 { if !OVERLAY_ROOT.is_null(){platform::lvx_object_delete(OVERLAY_ROOT);OVERLAY_ROOT=ptr::null_mut();} OVERLAY.store(0,Ordering::Release);return 0; }
        if OVERLAY_ROOT.is_null() {
            let display:unsafe extern "C" fn()->*mut core::ffi::c_void=core::mem::transmute(0x1C02F869usize);
            let system:unsafe extern "C" fn(*mut core::ffi::c_void)->*mut core::ffi::c_void=core::mem::transmute(0x0C588DC9usize);
            let layer=system(display()); if layer.is_null(){return -5;} OVERLAY_ROOT=platform::object_create(layer); if OVERLAY_ROOT.is_null(){return -12;}
            platform::lvx_object_add_flag(OVERLAY_ROOT,1<<18); platform::lv_obj_set_style_bg_color(OVERLAY_ROOT,0x32D583,0);
        }
        platform::lvx_object_set_size(OVERLAY_ROOT,d as i32,d as i32); platform::lv_obj_set_style_bg_opa(OVERLAY_ROOT,(a*255/100) as u8,0); platform::lv_obj_set_style_radius(OVERLAY_ROOT,(d/2) as i32,0);
    }
    OVERLAY.store(o,Ordering::Release);0
}
pub extern "C" fn shortcut(o:u32,a:u32)->i32 {
    if !supported()||!owner(o)||a>8{return -95}
    match a {
        1 => { let current=crate::brightness::get(); if current<0{return current} crate::brightness::set(if current<600{1200}else{400}) },
        2 => crate::cube_development::media(o,2,0,0),
        3 => { let current=crate::screen_timeout::get_ms(); if current<0{return current} crate::screen_timeout::set_ms(if current==0{60000}else{0}) },
        7 => crate::cube_development::media(o,1,0,0),
        8 => { let current=crate::cube_runtime::get_screen_flip(o); if current<0{return current} crate::cube_runtime::set_screen_flip(o,(current==0) as u32) },
        _ => 0,
    }
}
#[cfg(all(not(chaos_lvgl8),chaos_target_generated))]
pub(crate) mod capture;
#[cfg(all(not(chaos_lvgl8),chaos_target_generated))]
pub use capture::{media, media_state};
#[cfg(any(chaos_lvgl8, not(chaos_target_generated)))]
pub extern "C" fn media(_:u32,_:u32,_:u32,_:u32)->i32{-95}
#[cfg(any(chaos_lvgl8, not(chaos_target_generated)))]
pub extern "C" fn media_state(_:u32)->i32{-95}
unsafe extern "C" fn transition_tick(_timer:*mut core::ffi::c_void) {
    if !TRANSITION_OVERLAY.is_null(){platform::lvx_object_delete(TRANSITION_OVERLAY);TRANSITION_OVERLAY=ptr::null_mut();}
    if !TRANSITION_TIMER.is_null(){platform::lv_timer_del(TRANSITION_TIMER);TRANSITION_TIMER=ptr::null_mut();}
}
unsafe fn start_transition(ms:u32) {
    if !TRANSITION_OVERLAY.is_null(){platform::lvx_object_delete(TRANSITION_OVERLAY);TRANSITION_OVERLAY=ptr::null_mut();}
    let display:unsafe extern "C" fn()->*mut core::ffi::c_void=core::mem::transmute(0x1C02F869usize);
    let system:unsafe extern "C" fn(*mut core::ffi::c_void)->*mut core::ffi::c_void=core::mem::transmute(0x0C588DC9usize);
    let layer=system(display()); if layer.is_null(){return;}
    let object=platform::object_create(layer); if object.is_null(){return;}
    platform::lvx_object_set_size(object,336,480);platform::lvx_object_add_flag(object,1<<18);platform::lv_obj_set_style_bg_color(object,0x000000,0);platform::lv_obj_set_style_bg_opa(object,210,0);platform::lvx_object_align(object,platform::LV_ALIGN_TOP_LEFT,0,0);TRANSITION_OVERLAY=object;
    TRANSITION_TIMER=platform::lv_timer_create(transition_tick,ms,ptr::null_mut());
}
unsafe fn app_ptr(id:u32)->*mut core::ffi::c_void { platform::app_lookup(id) }
unsafe fn app_id(app: *mut core::ffi::c_void) -> u32 {
    if app.is_null() { return 0; }
    let address = app as usize;
    if address & 3 != 0 { return 0; }
    ptr::read_volatile((address + 0x16) as *const u16) as u32
}
unsafe fn callback_slot(app: u32) -> Option<usize> {
    APP_CALLBACKS.iter().position(|slot| slot.app == app)
}
unsafe fn callback_slot_or_free(app: u32) -> Option<usize> {
    callback_slot(app).or_else(|| APP_CALLBACKS.iter().position(|slot| slot.app == 0))
}
unsafe fn notify(app:u32,event:u32) { let owner=TRANSITIONS.load(Ordering::Acquire); if owner!=0 { if let Some(h)=TRANSITION_HANDLER { let duration=h(app,event,platform::motion_milliseconds().unwrap_or(0)); if duration!=0 {start_transition(duration);} } } }
unsafe extern "C" fn app_create(app:*mut core::ffi::c_void,parent:u32,data:u32)->u32 {
    let original=callback_slot(app as u32).map(|i|APP_CALLBACKS[i].create).unwrap_or(0);
    let f:unsafe extern "C" fn(*mut core::ffi::c_void,u32,u32)->u32=core::mem::transmute(if original!=0{original}else{0x0C547699});
    let result=f(app,parent,data); notify(app_id(app),1); result
}
unsafe extern "C" fn app_foreground(app:*mut core::ffi::c_void) {
    let original=callback_slot(app as u32).map(|i|APP_CALLBACKS[i].foreground).unwrap_or(0);
    let f:unsafe extern "C" fn(*mut core::ffi::c_void)=core::mem::transmute(if original!=0{original}else{0x0C547765});
    f(app); notify(app_id(app),1);
}
unsafe extern "C" fn app_hide(app:*mut core::ffi::c_void) {
    let original=callback_slot(app as u32).map(|i|APP_CALLBACKS[i].hide).unwrap_or(0);
    let f:unsafe extern "C" fn(*mut core::ffi::c_void)=core::mem::transmute(if original!=0{original}else{0x0C5475F9});
    f(app); notify(app_id(app),2);
}
unsafe extern "C" fn app_destroy(app:*mut core::ffi::c_void) {
    let original=callback_slot(app as u32).map(|i|APP_CALLBACKS[i].destroy).unwrap_or(0);
    let f:unsafe extern "C" fn(*mut core::ffi::c_void)=core::mem::transmute(if original!=0{original}else{0x0C54751D});
    f(app); notify(app_id(app),2);
}
unsafe fn patch_app(id:u32) {
    let app=app_ptr(id);if app.is_null(){return;}
    let p=app.cast::<u32>();let create=ptr::read_volatile(p.add(0x4c/4));let front=ptr::read_volatile(p.add(0x50/4));let hide=ptr::read_volatile(p.add(0x5c/4));let destroy=ptr::read_volatile(p.add(0x64/4));
    let stock_create=0x0C547699;let stock_front=0x0C547765;let stock_hide=0x0C5475F9;let stock_destroy=0x0C54751D;
    if create!=stock_create&&create!=app_create as *const () as u32&&front!=stock_front&&front!=app_foreground as *const () as u32&&hide!=stock_hide&&hide!=app_hide as *const () as u32&&destroy!=stock_destroy&&destroy!=app_destroy as *const () as u32{return;}
    let Some(slot)=callback_slot_or_free(app as u32) else{return;};
    if APP_CALLBACKS[slot].app==0 {APP_CALLBACKS[slot]=AppCallbacks{app:app as u32,create,foreground:front,hide,destroy};}
    if create==stock_create {ptr::write_volatile(p.add(0x4c/4),app_create as *const () as u32)}
    if front==stock_front {ptr::write_volatile(p.add(0x50/4),app_foreground as *const () as u32)}
    if hide==stock_hide {ptr::write_volatile(p.add(0x5c/4),app_hide as *const () as u32)}
    if destroy==stock_destroy {ptr::write_volatile(p.add(0x64/4),app_destroy as *const () as u32)}
}
unsafe extern "C" fn app_show(id:u32,arg:u32,input:u32,output:u32)->u32 {
    patch_app(id);
    let stock: unsafe extern "C" fn(u32,u32,u32,u32)->u32 = core::mem::transmute(if APP_SHOW_ORIGINAL!=0{APP_SHOW_ORIGINAL}else{0x0CA6CC99});
    let result=stock(id,arg,input,output);
    let owner=TRANSITIONS.load(Ordering::Acquire); let now=platform::motion_milliseconds().unwrap_or(0); if owner!=0 { if let Some(h)=TRANSITION_HANDLER {let duration=h(id,1,now);if duration!=0{start_transition(duration);}} }
    result
}
unsafe fn install_table()->i32 {
    let slot=0x200EB688usize as *mut u32; let current=ptr::read_volatile(slot); if current==0{return -95;}
    if APP_HOOKED{return 0;} APP_TABLE_ORIGINAL=current;
    for i in 0..15 { APP_TABLE[i]=ptr::read_volatile((current as usize as *const u32).add(i)); }
    if APP_TABLE[6]==0{return -95;} APP_SHOW_ORIGINAL=APP_TABLE[6];
    APP_TABLE[6]=app_show as *const () as u32; ptr::write_volatile(slot,APP_TABLE.as_mut_ptr() as u32); APP_HOOKED=true;0
}
unsafe fn uninstall_table()->i32 {
    if !APP_HOOKED{return 0;}
    for slot in APP_CALLBACKS.iter_mut().filter(|slot|slot.app!=0) {
        let app=slot.app as *mut u32;
        if ptr::read_volatile(app.add(0x4c/4))==app_create as *const () as u32 {ptr::write_volatile(app.add(0x4c/4),slot.create);}
        if ptr::read_volatile(app.add(0x50/4))==app_foreground as *const () as u32 {ptr::write_volatile(app.add(0x50/4),slot.foreground);}
        if ptr::read_volatile(app.add(0x5c/4))==app_hide as *const () as u32 {ptr::write_volatile(app.add(0x5c/4),slot.hide);}
        if ptr::read_volatile(app.add(0x64/4))==app_destroy as *const () as u32 {ptr::write_volatile(app.add(0x64/4),slot.destroy);}
        *slot=EMPTY_CALLBACKS;
    }
    ptr::write_volatile(0x200EB688usize as *mut u32,APP_TABLE_ORIGINAL);APP_SHOW_ORIGINAL=0;APP_HOOKED=false;0
}
pub extern "C" fn transitions(o:u32,h:Option<TransitionHandler>)->i32 { if !supported()||!transition_owner(o){return -95} unsafe { if h.is_some(){let rc=install_table();if rc<0{return rc} TRANSITION_HANDLER=h; TRANSITIONS.store(o,Ordering::Release)}else if TRANSITIONS.compare_exchange(o,0,Ordering::AcqRel,Ordering::Acquire).is_err(){return -16}else{TRANSITION_HANDLER=None;uninstall_table();} } 0 }
