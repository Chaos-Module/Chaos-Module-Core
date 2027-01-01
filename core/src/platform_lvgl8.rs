//! N67 LVGL8/native ABI adapter. Shared pages and components remain unchanged.
#![allow(dead_code)]
use core::{ffi::c_void, ptr};
use crate::generated_symbols::*;
#[path="platform/identity.rs"] pub mod identity;
#[cfg(any(feature="p2-probe", feature="cube-intake"))]
#[path="platform/n67_modules.rs"] pub(crate) mod native_modules;
#[cfg(any(feature="p2-probe", feature="cube-intake"))]
#[path="platform/directory.rs"] pub(crate) mod directory;
#[cfg(feature="cube-intake")]
#[path="platform/n67_l2.rs"] pub(crate) mod l2;
#[cfg(all(feature="cube-intake", chaos_connect_plugin))]
#[path="platform/p67_storage.rs"] pub(crate) mod p67_storage;
#[cfg(all(feature="cube-intake", chaos_n67_scoped_files))]
#[path="platform/log_mask.rs"] pub(crate) mod log_mask;
#[cfg(all(feature="cube-intake", chaos_n67_scoped_files))]
#[path="platform/n67_radio.rs"] pub(crate) mod n67_radio;

#[cfg(all(feature="cube-intake", chaos_n67))]
#[path="platform/n67_memory.rs"] pub(crate) mod p67_memory;
#[cfg(all(feature="cube-intake", chaos_n67))]
#[path="platform"]
mod services {
    pub(crate) mod p67_apps;
    pub(crate) mod p67_health;
    pub(crate) mod n67_display;
}
#[cfg(all(feature="cube-intake", chaos_n67))]
pub(crate) use services::{p67_apps, p67_health, n67_display as watch_display};
#[cfg(all(feature="cube-intake",chaos_n67))]
#[path="platform/local_device.rs"] pub(crate) mod local_device;

#[cfg(all(feature="cube-intake", chaos_n67))]
#[path="platform/n67_view.rs"] pub(crate) mod n67_view;
#[cfg(all(feature="cube-intake", chaos_n67))]
#[path="platform/n67_activity.rs"] pub(crate) mod p67_transitions;
#[cfg(all(feature="cube-intake", chaos_n67))]
pub(crate) fn live_record(p: u32, len: u32) -> bool {
    p & 3 == 0 && p67_memory::ram(p, len)
}

pub const LV_ALIGN_TOP_LEFT:u32=1;
pub const LV_ALIGN_TOP_MID:u32=2;
pub const LV_ALIGN_LEFT_MID:u32=7;
pub const LV_ALIGN_CENTER:u32=9;
pub const LV_DIR_VER:u32=12;
pub const LV_SCROLLBAR_MODE_OFF:u32=0;
pub const LV_OBJ_FLAG_HIDDEN:u32=1;
pub const LV_OBJ_FLAG_CLICKABLE:u32=2;
pub const LV_OBJ_FLAG_SCROLLABLE:u32=16;
pub const LV_OBJ_FLAG_EVENT_BUBBLE:u32=0x4000;
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub const LIST_INDICATOR_EVENTS: (u32, u32) = (11, 35); // Scroll, Delete.
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub const LV_OBJ_FLAG_FLOATING: u32 = 0x40000;
#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub unsafe fn list_scroll_bottom(object: *mut c_void) -> i32 {
    let call: unsafe extern "C" fn(*mut c_void) -> i16 =
        core::mem::transmute(SYMBOLS.lv_obj_get_scroll_bottom);
    i32::from(call(object))
}
pub const O_RDONLY:i32=FS_O_RDONLY;
pub const O_WRONLY:i32=FS_O_WRONLY;
pub const O_CREAT:i32=FS_O_CREAT;
pub const O_TRUNC:i32=FS_O_TRUNC;
pub type LvTimerCb=unsafe extern "C" fn(*mut c_void);

unsafe fn create(address:usize,parent:*mut c_void)->*mut c_void {
    let f:unsafe extern "C" fn(*mut c_void)->*mut c_void=core::mem::transmute(address);f(parent)
}
unsafe fn unary(address:usize,object:*mut c_void) {
    let f:unsafe extern "C" fn(*mut c_void)=core::mem::transmute(address);f(object)
}
unsafe fn number(address:usize,object:*mut c_void,value:u32) {
    let f:unsafe extern "C" fn(*mut c_void,u32)=core::mem::transmute(address);f(object,value)
}
unsafe fn style(object:*mut c_void,property:u32,value:u32,selector:u32) {
    let f:unsafe extern "C" fn(*mut c_void,u32,u32,u32)=core::mem::transmute(SYMBOLS.lv_obj_set_local_style_prop);
    f(object,property,value,selector);
}

pub unsafe fn object_create(parent:*mut c_void)->*mut c_void {create(SYMBOLS.lv_obj_create,parent)}
pub unsafe fn object_remove_styles(object:*mut c_void) {unary(SYMBOLS.lv_obj_remove_style_all,object)}
pub unsafe fn lvx_page_content_create(parent:*mut c_void)->*mut c_void {
    let object=object_create(parent);
    if !object.is_null() {object_remove_styles(object);lv_obj_set_style_bg_opa(object,0,0);}
    object
}
pub unsafe fn lvx_label_create(parent:*mut c_void)->*mut c_void {create(SYMBOLS.lv_label_create,parent)}
pub unsafe fn lv_image_create(parent:*mut c_void)->*mut c_void {create(SYMBOLS.lv_img_create,parent)}
pub unsafe fn lv_bar_create(parent:*mut c_void)->*mut c_void {
    // This AP has no verified standalone bar-create wrapper. Its stock UI
    // creates the actual bar class then initializes the object. The former
    // candidate 0x0C24FD51 creates a 44-byte LED, too small for bar setters.
    let allocate:unsafe extern "C" fn(*const c_void,*mut c_void)->*mut c_void=
        core::mem::transmute(SYMBOLS.lv_obj_class_create_obj);
    let object=allocate(SYMBOLS.lv_bar_class as *const c_void,parent);
    if !object.is_null() {unary(SYMBOLS.lv_obj_class_init_obj,object);}
    object
}
pub unsafe fn lvx_object_delete(object:*mut c_void) {
    #[cfg(chaos_target_generated)]
    crate::motion::forget_tree(object);
    unary(SYMBOLS.lv_obj_delete,object)
}
pub unsafe fn lvx_label_set_text(label:*mut c_void,text:*const u8) {
    let f:unsafe extern "C" fn(*mut c_void,*const u8)=core::mem::transmute(SYMBOLS.lv_label_set_text);f(label,text)
}
pub unsafe fn lv_image_set_src(image:*mut c_void,source:*const c_void) {
    let f:unsafe extern "C" fn(*mut c_void,*const c_void)=core::mem::transmute(SYMBOLS.lv_img_set_src);f(image,source)
}
pub unsafe fn lvx_object_set_size(object:*mut c_void,w:i32,h:i32) {
    let f:unsafe extern "C" fn(*mut c_void,i32,i32)=core::mem::transmute(SYMBOLS.lv_obj_set_size);f(object,w,h)
}
pub unsafe fn lvx_object_align(object:*mut c_void,align:u32,x:i32,y:i32) {
    style(object,9,align,0);style(object,7,x as u32,0);style(object,8,y as u32,0);
}
pub unsafe fn lvx_object_add_flag(object:*mut c_void,flags:u32) {number(SYMBOLS.lv_obj_add_flag,object,flags)}
pub unsafe fn lv_obj_clear_flag(object:*mut c_void,flags:u32) {number(SYMBOLS.lv_obj_clear_flag,object,flags)}
pub unsafe fn lv_obj_set_scroll_dir(object:*mut c_void,direction:u32) {number(SYMBOLS.lv_obj_set_scroll_dir,object,direction)}
pub unsafe fn lv_obj_set_scrollbar_mode(object:*mut c_void,mode:u32) {number(SYMBOLS.lv_obj_set_scrollbar_mode,object,mode)}
pub unsafe fn lv_obj_set_style_bg_color(object:*mut c_void,color:u32,selector:u32) {style(object,32,0xff000000|(color&0xffffff),selector)}
pub unsafe fn lv_obj_set_style_bg_opa(object:*mut c_void,opacity:u8,selector:u32) {style(object,33,opacity as u32,selector)}
pub unsafe fn lv_obj_set_style_radius(object:*mut c_void,radius:i32,selector:u32) {style(object,11,radius as u32,selector)}
pub unsafe fn text_color(object:*mut c_void,color:u32) {style(object,85,0xff000000|(color&0xffffff),0)}
pub unsafe fn text_opacity(object:*mut c_void,opacity:u8) {style(object,86,opacity as u32,0)}

// Native font objects are cached for the resident image lifetime. No allocator
// ownership crosses into the shared component library. UI thread only.
static mut FONTS:[*mut c_void;7]=[ptr::null_mut();7];
pub unsafe fn lvx_style_apply(object:*mut c_void,size:usize,opacity:u8,selector:u32)->i32 {
    let index=match size {24=>0,28=>1,32=>2,40=>3,26=>4,20=>5,36=>6,_=>return -1};
    let cached=ptr::addr_of_mut!(FONTS).cast::<*mut c_void>().add(index);
    if (*cached).is_null() {
        let make:unsafe extern "C" fn(*const u8,i16,i16)->*mut c_void=core::mem::transmute(SYMBOLS.lvx_font_create);
        *cached=make(b"MiSans-Medium\0".as_ptr(),size as i16,0);
    }
    if (*cached).is_null() {return -1;}
    style(object,87,*cached as u32,selector);style(object,86,opacity as u32,selector);0
}
pub unsafe fn lv_obj_add_event_cb(object:*mut c_void,callback:*const c_void,filter:u32,data:*mut c_void) {
    let _=subscribe(object,callback,filter,data);
}
pub(crate) unsafe fn subscribe(object:*mut c_void,callback:*const c_void,filter:u32,data:*mut c_void)->bool {
    let f:unsafe extern "C" fn(*mut c_void,*const c_void,u32,*mut c_void)->*mut c_void=core::mem::transmute(SYMBOLS.lv_obj_add_event_cb);
    !f(object,callback,filter,data).is_null()
}
pub unsafe fn lv_event_get_code(event:*mut c_void)->u32 {if event.is_null() {0}else{*event.cast::<u8>().add(8) as u32 & 0x7f}}

pub unsafe fn motion_event_object(event: *mut c_void) -> *mut c_void {
    if event.is_null() { ptr::null_mut() } else { *event.cast::<*mut c_void>() }
}

#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub const LV_EVENT_GESTURE: u32 = 12;

#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub unsafe fn touch_point(event: *mut c_void) -> Option<(i32, i32)> {
    let input = event.cast::<*mut c_void>().add(4).read();
    if input.is_null() { return None; }
    let get: unsafe extern "C" fn(*mut c_void, *mut i16) = core::mem::transmute(SYMBOLS.lv_indev_get_point);
    let mut point = [-1; 2];
    get(input, point.as_mut_ptr());
    (point[0] >= 0 && point[1] >= 0).then_some((i32::from(point[0]), i32::from(point[1])))
}

#[cfg(all(feature = "cube-intake", chaos_target_generated))]
pub unsafe fn consume_right_gesture(event: *mut c_void) -> bool {
    // Native event dispatch stores its parameter at +16. A gesture carries
    // the triggering input device, whose direction is read by the Lua binding.
    let input = event.cast::<*mut c_void>().add(4).read();
    if input.is_null() || input.cast::<u8>().add(0x40).read() >> 4 != 2 {
        return false;
    }
    let wait: unsafe extern "C" fn(*mut c_void) =
        core::mem::transmute(SYMBOLS.lv_indev_wait_release);
    wait(input);
    true
}

pub unsafe fn motion_milliseconds() -> Option<u32> {
    let call: unsafe extern "C" fn(u32, *mut Timespec) -> i32 =
        core::mem::transmute(SYMBOLS.nuttx_clock_gettime);
    let mut time = Timespec { seconds: 0, nanoseconds: 0 };
    if call(0, &mut time) != 0 || time.seconds < 0 || !(0..1_000_000_000).contains(&time.nanoseconds) {
        return None;
    }
    Some((time.seconds as u64).wrapping_mul(1_000).wrapping_add(time.nanoseconds as u64 / 1_000_000) as u32)
}
pub unsafe fn lv_timer_create(callback:LvTimerCb,period:u32,data:*mut c_void)->*mut c_void {
    let f:unsafe extern "C" fn(LvTimerCb,u32,*mut c_void)->*mut c_void=core::mem::transmute(SYMBOLS.lv_timer_create);f(callback,period,data)
}
pub unsafe fn lv_timer_del(timer:*mut c_void) {unary(SYMBOLS.lv_timer_del,timer)}
pub unsafe fn lv_bar_set_range(object:*mut c_void,min:i32,max:i32) {
    let f:unsafe extern "C" fn(*mut c_void,i32,i32)=core::mem::transmute(SYMBOLS.lv_bar_set_range);f(object,min,max)
}
pub unsafe fn lv_bar_set_value(object:*mut c_void,value:i32,animation:u32) {
    let f:unsafe extern "C" fn(*mut c_void,i32,u32)=core::mem::transmute(SYMBOLS.lv_bar_set_value);f(object,value,animation)
}
pub unsafe fn app_lookup(id:u32)->*mut c_void {
    let f:unsafe extern "C" fn(u16)->*mut c_void=core::mem::transmute(SYMBOLS.app_lookup);f(id as u16)
}
pub unsafe fn app_install(app:*const c_void,pages:*const *const c_void,count:u32) {
    let f:unsafe extern "C" fn(*const c_void,*const *const c_void,u32)=core::mem::transmute(SYMBOLS.app_install);f(app,pages,count)
}
pub unsafe fn app_launcher_add(id:u16)->i32 {
    let load:unsafe extern "C" fn(*mut c_void)->*mut c_void=core::mem::transmute(SYMBOLS.launcher_load_app_info);
    let insert:unsafe extern "C" fn(*mut c_void)=core::mem::transmute(SYMBOLS.launcher_page_insert_icon);
    let app=app_lookup(id as u32);if app.is_null() {return -1;}
    let record=load(app);if record.is_null() {return -1;} insert(record);0
}
pub unsafe fn activity_page_goto(key:u32,data:u32,param:u32,callbacks:u32)->i32 {
    let f:unsafe extern "C" fn(u32,u32,u32,u32)->i32=core::mem::transmute(SYMBOLS.activity_page_goto);f(key,data,param,callbacks)
}
pub unsafe fn activity_page_finish(page:*mut c_void)->i32 {
    let f:unsafe extern "C" fn(*mut c_void)->i32=core::mem::transmute(SYMBOLS.activity_page_finish);f(page)
}
pub unsafe fn activity_page_back() {
    let f:unsafe extern "C" fn()=core::mem::transmute(SYMBOLS.activity_page_back);f()
}
#[repr(C)] struct Timespec {seconds:i64,nanoseconds:i32}
pub unsafe fn realtime_seconds()->Option<i64> {
    let f:unsafe extern "C" fn(u32,*mut Timespec)->i32=core::mem::transmute(SYMBOLS.nuttx_clock_gettime);
    let mut value=Timespec{seconds:0,nanoseconds:0};if f(0,&mut value)==0 && value.seconds>0 {Some(value.seconds)}else{None}
}
pub unsafe fn fs_open(path:*const u8,flags:i32,mode:i32)->i32 {
    let f:unsafe extern "C" fn(*const u8,i32,i32)->i32=core::mem::transmute(SYMBOLS.nuttx_open);f(path,flags,mode)
}
pub unsafe fn fs_read(fd:i32,buffer:*mut c_void,length:u32)->i32 {
    let f:unsafe extern "C" fn(i32,*mut c_void,u32)->i32=core::mem::transmute(SYMBOLS.nuttx_read);f(fd,buffer,length)
}
pub unsafe fn fs_write(fd:i32,buffer:*const c_void,length:u32)->i32 {
    let f:unsafe extern "C" fn(i32,*const c_void,u32)->i32=core::mem::transmute(SYMBOLS.nuttx_write);f(fd,buffer,length)
}
pub unsafe fn fs_close(fd:i32)->i32 {
    let f:unsafe extern "C" fn(i32)->i32=core::mem::transmute(SYMBOLS.nuttx_close);f(fd)
}
pub fn runtime_property(key:&[u8],value:&mut[u8;256])->bool {
    if key.last()!=Some(&0) {return false;}value.fill(0);
    let f:unsafe extern "C" fn(*const u8,*mut u8,*const u8)->i32=unsafe{core::mem::transmute(SYMBOLS.property_get)};
    let length=unsafe{f(key.as_ptr(),value.as_mut_ptr(),b"\0".as_ptr())};
    length>0 && length<256 && value[length as usize]==0 && core::str::from_utf8(&value[..length as usize]).is_ok()
}
pub fn runtime_model(value:&mut[u8;256])->bool {identity::read_model(runtime_property,value)}
#[cfg(feature="cube-intake")]
#[path="platform/file_image.rs"]
pub(crate) mod file_image;

/// Exact-target public LVGL coordinate ABI, no private layout exposed to pages.
pub unsafe fn keyboard_scroll_x(object:*mut c_void)->i32 {
    let call:unsafe extern "C" fn(*mut c_void)->i32=core::mem::transmute(SYMBOLS.lv_obj_get_scroll_x);
    call(object)
}
#[cfg(chaos_target_generated)]
pub unsafe fn list_scroll_y(object: *mut c_void) -> i32 {
    let call: unsafe extern "C" fn(*mut c_void) -> i32 = core::mem::transmute(SYMBOLS.lv_obj_get_scroll_y);
    call(object)
}
#[cfg(chaos_target_generated)]
pub unsafe fn list_scroll_to_y(object: *mut c_void, y: i32) {
    let layout: unsafe extern "C" fn(*mut c_void) =
        core::mem::transmute(SYMBOLS.lv_obj_update_layout);
    let scroll: unsafe extern "C" fn(*mut c_void, i16, u32) =
        core::mem::transmute(SYMBOLS.lv_obj_scroll_to_y);
    layout(object);
    scroll(object, y.clamp(0, i16::MAX as i32) as i16, 0);
}
pub unsafe fn keyboard_scroll_to_x(object:*mut c_void,x:i32) {
    let call:unsafe extern "C" fn(*mut c_void,i32,u32)=core::mem::transmute(SYMBOLS.lv_obj_scroll_to_x);
    call(object,x,0);
}

#[cfg(feature="cube-intake")]
#[path="platform/calendar.rs"]
pub(crate) mod calendar;

#[cfg(feature="cube-intake")]
#[path="platform/rotation.rs"]
pub(crate) mod rotation;

#[cfg(feature="cube-intake")]
#[path="platform/about.rs"]
pub(crate) mod about;

#[cfg(feature="cube-intake")]
#[path="platform/terminal.rs"]
pub(crate) mod terminal;
