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
static MEDIA: AtomicU32=AtomicU32::new(0);
static TRANSITIONS: AtomicU32=AtomicU32::new(0);
static mut TRANSITION_HANDLER: Option<TransitionHandler> = None;
static mut FRAME: [u8; 336*480*3] = [0; 336*480*3];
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
static mut RECORD_TIMER: *mut core::ffi::c_void = core::ptr::null_mut();
static mut RECORD_FRAME: u32 = 0;
static mut RECORD_FORMAT: u32 = 0;
static mut RECORD_STARTED: u32 = 0;
static mut RECORD_STREAM_FD: i32 = -1;
static mut RECORD_SEQUENCE: u32 = 0;
static mut OVERLAY_ROOT: *mut core::ffi::c_void = core::ptr::null_mut();

// The old Chaos implementation starts quick apps from an icon surface on the
// home layer.  The native show request is held until that surface has finished
// the firmware's own 200 ms entrance animation.
static mut SPLASH: *mut core::ffi::c_void = core::ptr::null_mut();
static mut SPLASH_TOP: *mut core::ffi::c_void = core::ptr::null_mut();
static mut SPLASH_APP: u32 = 0;
static mut SPLASH_START: u32 = 0;
static mut SPLASH_DRAWN: bool = false;
static mut SPLASH_LAUNCHED: bool = false;
static mut SPLASH_READY: u8 = 0;
static mut DEFERRED_SHOW: Option<(u32, u32)> = None;
static mut SPLASH_CONTEXT: [u32; 14] = [0; 14];
static mut SPLASH_IN: [u32; 2] = [0; 2];
static mut SPLASH_OUT: [u32; 2] = [0; 2];
static mut SPLASH_TIMER: *mut core::ffi::c_void = core::ptr::null_mut();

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
unsafe fn p67_ioctl(fd:i32, request:u32, arg:*mut u32)->i32 {
    let f: unsafe extern "C" fn(i32,u32,usize)->i32 = core::mem::transmute(crate::generated_symbols::SYMBOLS.nuttx_ioctl);
    f(fd,request,arg as usize)
}
unsafe fn write_all(fd:i32, bytes:&[u8])->bool {
    let mut at=0; while at<bytes.len() { let n=platform::fs_write(fd,bytes[at..].as_ptr().cast(),(bytes.len()-at) as u32); if n<=0{return false} at+=n as usize; } true
}
unsafe fn crc32(bytes:&[u8])->u32 { let mut c=!0u32; for &b in bytes {c^=b as u32;for _ in 0..8{c=(c>>1)^((0xedb88320u32)&(0u32.wrapping_sub(c&1)));}} !c }
unsafe fn apng_chunk(fd:i32,tag:[u8;4],data:&[u8])->bool { let mut h=[0u8;8];h[..4].copy_from_slice(&(data.len() as u32).to_be_bytes());h[4..].copy_from_slice(&tag);let mut c=!0u32;for &b in &tag{c^=b as u32;for _ in 0..8{c=(c>>1)^((0xedb88320u32)&(0u32.wrapping_sub(c&1)));}}for &b in data{c^=b as u32;for _ in 0..8{c=(c>>1)^((0xedb88320u32)&(0u32.wrapping_sub(c&1)));}}let crc=!c;write_all(fd,&h)&&write_all(fd,data)&&write_all(fd,&crc.to_be_bytes()) }
unsafe fn apng_start()->i32 { let fd=platform::fs_open(b"/data/chaos/media/record.apng\0".as_ptr(),platform::O_WRONLY|platform::O_CREAT|platform::O_TRUNC,0o640);if fd<0{return fd;}if !write_all(fd,b"\x89PNG\r\n\x1a\n"){platform::fs_close(fd);return -5;}let mut ih=[0u8;13];ih[..4].copy_from_slice(&336u32.to_be_bytes());ih[4..8].copy_from_slice(&480u32.to_be_bytes());ih[8]=8;ih[9]=2;if !apng_chunk(fd,*b"IHDR",&ih){platform::fs_close(fd);return -5;}let mut actl=[0u8;8];actl[..4].copy_from_slice(&300u32.to_be_bytes());if !apng_chunk(fd,*b"acTL",&actl){platform::fs_close(fd);return -5;}RECORD_SEQUENCE=0;RECORD_STREAM_FD=fd;0 }
unsafe fn apng_frame()->bool {
    let fd=RECORD_STREAM_FD;if fd<0{return false;}
    let seq=RECORD_SEQUENCE;let mut ctl=[0u8;26];ctl[..4].copy_from_slice(&seq.to_be_bytes());ctl[4..8].copy_from_slice(&336u32.to_be_bytes());ctl[8..12].copy_from_slice(&480u32.to_be_bytes());ctl[20..22].copy_from_slice(&6u16.to_be_bytes());ctl[22..24].copy_from_slice(&1u16.to_be_bytes());if !apng_chunk(fd,*b"fcTL",&ctl){return false;}RECORD_SEQUENCE+=1;
    let mut z=[0u8;1024];let mut ad_a=1u32;let mut ad_b=0u32;
    for y in 0..480usize { let n=1+336*3;let final_block=y==479;let start=if y==0{z[0]=0x78;z[1]=1;2}else{0};let p=start;z[p]=if final_block{1}else{0};z[p+1..p+3].copy_from_slice(&(n as u16).to_le_bytes());z[p+3..p+5].copy_from_slice((!(n as u16)).to_le_bytes().as_ref());z[p+5]=0;for x in 0..1008usize{let v=FRAME[y*1008+x];z[p+6+x]=v;ad_a=(ad_a+v as u32)%65521;ad_b=(ad_b+ad_a)%65521;}if !apng_chunk(fd,*b"IDAT",&z[..p+6+1008]){return false;} }
    write_all(fd,&((ad_b<<16)|ad_a).to_be_bytes())
}
unsafe fn apng_finish(){if RECORD_STREAM_FD<0{return;}let fd=RECORD_STREAM_FD;let _=apng_chunk(fd,*b"IEND",&[]);platform::fs_close(fd);RECORD_STREAM_FD=-1;}
unsafe fn capture_bmp(path: &[u8])->i32 {
    let fb=b"/dev/fb0\0"; let fd=platform::fs_open(fb.as_ptr(),platform::O_RDONLY,0); if fd<0{return fd;}
    let mut video=[0u32;8]; if p67_ioctl(fd,0x2801,video.as_mut_ptr())<0 {platform::fs_close(fd);return -95;}
    let mut plane=[0u32;8]; if p67_ioctl(fd,0x2802,plane.as_mut_ptr())<0 {platform::fs_close(fd);return -95;}
    let vb=core::slice::from_raw_parts(video.as_ptr().cast::<u8>(),32);
    let pb=core::slice::from_raw_parts(plane.as_ptr().cast::<u8>(),32);
    if vb[0]!=12 || u16::from_le_bytes([vb[2],vb[3]])!=336 || u16::from_le_bytes([vb[4],vb[5]])!=480
        || u16::from_le_bytes([pb[8],pb[9]])!=1008 || pb[11]!=24 {platform::fs_close(fd);return -95;}
    let seek:unsafe extern "C" fn(i32,i64,u32)->i64=core::mem::transmute(0x0C1D0525usize);
    let x=plane[5] as u64; let y=plane[6] as u64; let offset=y*1008+x*3;
    if x!=0 || offset+(FRAME.len() as u64)>plane[1] as u64 {platform::fs_close(fd);return -95;}
    if seek(fd,offset as i64,0)!=offset as i64 {platform::fs_close(fd);return -5;}
    let mut used=0usize; while used<FRAME.len(){let n=platform::fs_read(fd,FRAME.as_mut_ptr().add(used).cast(),(FRAME.len()-used) as u32);if n<=0{platform::fs_close(fd);return -5}used+=n as usize;}
    platform::fs_close(fd);
    let fallback=b"/data/offlinelog/screenshot.bmp\0"; let mut out=platform::fs_open(path.as_ptr(),platform::O_WRONLY|platform::O_CREAT|platform::O_TRUNC,0o640); if out<0 { out=platform::fs_open(fallback.as_ptr(),platform::O_WRONLY|platform::O_CREAT|platform::O_TRUNC,0o640); } if out<0{return out;}
    let mut head=[0u8;54]; head[0]=b'B';head[1]=b'M';let total=(54+FRAME.len()) as u32;head[2..6].copy_from_slice(&total.to_le_bytes());head[10..14].copy_from_slice(&(54u32).to_le_bytes());head[14..18].copy_from_slice(&(40u32).to_le_bytes());head[18..22].copy_from_slice(&(336u32).to_le_bytes());head[22..26].copy_from_slice(&(480u32).to_le_bytes());head[26..28].copy_from_slice(&(1u16).to_le_bytes());head[28..30].copy_from_slice(&(24u16).to_le_bytes());head[34..38].copy_from_slice(&(FRAME.len() as u32).to_le_bytes());
    let ok=write_all(out,&head)&&write_all(out,&FRAME);platform::fs_close(out);if ok{0}else{-5}
}
unsafe extern "C" fn record_tick(_timer:*mut core::ffi::c_void) {
    if MEDIA.load(Ordering::Acquire) & 1 == 0 { return; }
    let now=platform::motion_milliseconds().unwrap_or(RECORD_STARTED);
    if RECORD_FRAME>=300 || now.wrapping_sub(RECORD_STARTED)>=300_000 { stop_recording(); MEDIA.fetch_and(!1,Ordering::AcqRel); return; }
    // Capture is performed on the LVGL timer task. The same validated fb0
    // reader is used for screenshots, while each frame receives a stable name
    // for the media browser and later APNG/GIF packaging.
    let mut path=[0u8;64]; let prefix=b"/data/chaos/media/record-"; path[..prefix.len()].copy_from_slice(prefix);
    let mut n=RECORD_FRAME; let mut digits=[b'0';8]; for i in (0..8).rev(){digits[i]=b'0'+(n%10) as u8;n/=10;} path[prefix.len()..prefix.len()+8].copy_from_slice(&digits);path[prefix.len()+8]=b'.';path[prefix.len()+9]=b'b';path[prefix.len()+10]=b'm';path[prefix.len()+11]=b'p';path[prefix.len()+12]=0;
    if RECORD_FORMAT==0 { let _=capture_bmp(b"/data/chaos/media/.record-stage.bmp\0"); if unsafe {apng_frame()} { RECORD_FRAME=RECORD_FRAME.wrapping_add(1); } } else if capture_bmp(&path[..prefix.len()+13]) == 0 { RECORD_FRAME = RECORD_FRAME.wrapping_add(1); }
}
unsafe fn start_recording() -> i32 {
    if !RECORD_TIMER.is_null() { return 0; }
    RECORD_FRAME=0; RECORD_STARTED=platform::motion_milliseconds().unwrap_or(0); if RECORD_FORMAT==0 {if apng_start()<0{return -5;}}
    let mkdir:unsafe extern "C" fn(*const u8,u32)->i32=core::mem::transmute(0x0C1D05E9usize); let _=mkdir(b"/data/chaos/media\0".as_ptr(),0o755);
    RECORD_TIMER=platform::lv_timer_create(record_tick, 67, ptr::null_mut());
    if RECORD_TIMER.is_null() { -12 } else { 0 }
}
unsafe fn stop_recording() {
    if !RECORD_TIMER.is_null() { platform::lv_timer_del(RECORD_TIMER); RECORD_TIMER=ptr::null_mut(); } if RECORD_FORMAT==0 { apng_finish(); }
}
pub extern "C" fn media(o:u32,a:u32,_path:u32,_format:u32)->i32 {
    if !supported() || !owner(o) || a>4 { return -95; }
    if a==2 { unsafe { let rc=capture_bmp(b"/data/chaos/media/screenshot.bmp\0"); if rc<0{return rc;} } return 0; }
    if a==1 { unsafe { RECORD_FORMAT=_format; let rc=start_recording(); if rc<0{return rc;} } }
    if a==0 || a==4 { unsafe { stop_recording(); } }
    let old=MEDIA.load(Ordering::Acquire);
    let next=match a { 0=>old&!1, 1=>old|1, 3=>old&!2, 4=>0, _=>old };
    MEDIA.store(next,Ordering::Release); 0
}
pub extern "C" fn media_state(o:u32)->i32 { if !supported()||!owner(o){-95}else{MEDIA.load(Ordering::Acquire) as i32} }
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

unsafe extern "C" fn splash_event(event: *mut core::ffi::c_void) {
    if event.is_null() || ptr::read_volatile(event.cast::<u32>()) as *mut core::ffi::c_void != SPLASH { return; }
    let code = platform::lv_event_get_code(event);
    if code == 25 { SPLASH_DRAWN = true; }
    if code == 36 { SPLASH = core::ptr::null_mut(); SPLASH_APP = 0; }
}

unsafe fn splash_cancel() {
    let cover=SPLASH;
    SPLASH=core::ptr::null_mut(); SPLASH_TOP=core::ptr::null_mut(); SPLASH_APP=0;
    SPLASH_DRAWN=false; SPLASH_LAUNCHED=false; SPLASH_READY=0; DEFERRED_SHOW=None;
    if !cover.is_null() { platform::lvx_object_delete(cover); }
}

unsafe fn start_splash(id:u32)->bool {
    if SPLASH_TIMER.is_null() || !screen_on() || top_app_id() != 16 || id <= 255 { return false; }
    let screen:unsafe extern "C" fn()->*mut core::ffi::c_void=core::mem::transmute(crate::generated_symbols::SYMBOLS.display_get_default);
    let display=screen();
    if display.is_null() { return false; }
    let top_fn:unsafe extern "C" fn(*mut core::ffi::c_void)->*mut core::ffi::c_void=core::mem::transmute(0x0CAC0219usize);
    let top=top_fn(display);
    if top.is_null() { return false; }
    let node=platform::app_lookup(id);
    if node.is_null() { return false; }
    let icon=ptr::read_volatile((node as usize + 0x0c) as *const u32);
    if icon==0 || icon & 3 != 0 { return false; }
    splash_cancel();
    let cover=platform::object_create(top);
    if cover.is_null() { return false; }
    platform::lvx_object_set_size(cover,336,480);
    platform::lvx_object_align(cover,platform::LV_ALIGN_TOP_LEFT,0,0);
    platform::lvx_object_add_flag(cover,0x40000|0x2);
    let set_local_style:unsafe extern "C" fn(u32,u32,u32,u32)=core::mem::transmute(0x200BD925usize);
    set_local_style(cover as u32,0x1c,0,0);
    platform::lv_obj_set_style_bg_opa(cover,255,0);
    platform::lv_obj_add_event_cb(cover,splash_event as *const core::ffi::c_void,0,core::ptr::null_mut());
    let image_create:unsafe extern "C" fn(*mut core::ffi::c_void,u32)->*mut core::ffi::c_void=core::mem::transmute(0x0C588D59usize);
    let image=image_create(cover,0);
    if image.is_null() { platform::lvx_object_delete(cover); return false; }
    let image_source:unsafe extern "C" fn(*mut core::ffi::c_void,u32)=core::mem::transmute(0x0C5887A1usize);
    image_source(image,icon);
    platform::lv_obj_clear_flag(image,0x2);
    platform::lvx_object_align(image,platform::LV_ALIGN_CENTER,0,0);
    SPLASH=cover; SPLASH_TOP=top; SPLASH_APP=id; SPLASH_START=platform::motion_milliseconds().unwrap_or(0);
    SPLASH_DRAWN=false; SPLASH_LAUNCHED=false; SPLASH_READY=0;
    let animate:unsafe extern "C" fn(u32,u32,*const u32)=core::mem::transmute(0x0CA46249usize);
    animate(cover as u32,0,ptr::addr_of!(SPLASH_CONTEXT).cast());
    true
}

unsafe fn prepare_splash_context(input:u32) {
    let init:unsafe extern "C" fn(*mut u32)=core::mem::transmute(0x0CA45609usize);
    init(ptr::addr_of_mut!(SPLASH_CONTEXT).cast());
    SPLASH_CONTEXT[2]=0x33; SPLASH_CONTEXT[9]=168; SPLASH_CONTEXT[10]=240; SPLASH_CONTEXT[11]=200; SPLASH_CONTEXT[12]=0;
    if input != 0 && input & 3 == 0 && ptr::read_volatile(input as *const u32) == 0x0CA46249 {
        let context=ptr::read_volatile((input+4) as *const u32);
        if context != 0 && context & 3 == 0 {
            for index in 0..14 { SPLASH_CONTEXT[index]=ptr::read_volatile((context+(index as u32)*4) as *const u32); }
            SPLASH_CONTEXT[11]=200; SPLASH_CONTEXT[12]=0;
        }
    }
}

unsafe fn screen_on() -> bool {
    let state=ptr::read_volatile((0x2013F368u32+0x86a) as *const u8);
    state==2
}

unsafe fn top_app_id() -> u32 {
    let mgr=0x2013EDE4u32;
    let count=ptr::read_volatile(mgr as *const u16) as u32;
    let index=ptr::read_volatile((mgr+2) as *const u16) as u32;
    if count==0 || index==0 { return 0xffff; }
    let page_by_index:unsafe extern "C" fn(u32,u32)->u32=core::mem::transmute(0x0CA6A7CDusize);
    let desc=page_by_index(mgr,index-1);
    if desc==0 { return 0xffff; }
    ptr::read_volatile((desc+0x16) as *const u16) as u32
}

unsafe fn tick_splash() {
    if SPLASH.is_null() { return; }
    let now=platform::motion_milliseconds().unwrap_or(SPLASH_START);
    if !SPLASH_LAUNCHED {
        if !SPLASH_DRAWN && now.wrapping_sub(SPLASH_START)>=2000 { splash_cancel(); return; }
        if SPLASH_DRAWN && now.wrapping_sub(SPLASH_START)>=240 {
            if let Some((id,arg))=DEFERRED_SHOW.take() {
                let stock:unsafe extern "C" fn(u32,u32,u32,u32)->u32=core::mem::transmute(if APP_SHOW_ORIGINAL!=0{APP_SHOW_ORIGINAL}else{0x0CA6CC99});
                stock(id,arg,ptr::addr_of!(SPLASH_IN) as u32,ptr::addr_of!(SPLASH_OUT) as u32);
                SPLASH_LAUNCHED=true; SPLASH_START=now;
            }
        }
        return;
    }
    if now.wrapping_sub(SPLASH_START)>=180 { splash_cancel(); return; }
    let progress=now.wrapping_sub(SPLASH_START);
    platform::lv_obj_set_style_bg_opa(SPLASH,255u32.saturating_sub(progress*255/180) as u8,0);
    let invalidate:unsafe extern "C" fn(*mut core::ffi::c_void)=core::mem::transmute(0x0C10CBB5usize);
    invalidate(SPLASH);
}

pub(crate) unsafe fn tick() {
    tick_splash();
}

unsafe extern "C" fn splash_timer(_timer:*mut core::ffi::c_void) { tick_splash(); }
unsafe fn app_ptr(id:u32)->*mut core::ffi::c_void {
    // The public app_lookup returns the registry node. Lifecycle callbacks
    // live in the descriptor returned by the registry vtable's +0x4c slot.
    let table = ptr::read_volatile((0x200E_B640u32 + 0x18) as *const u32);
    if table & 3 != 0 { return core::ptr::null_mut(); }
    let lookup = ptr::read_volatile((table + 0x4c) as *const u32);
    if lookup & 1 == 0 { return core::ptr::null_mut(); }
    let f: unsafe extern "C" fn(u32) -> u32 = core::mem::transmute(lookup as usize);
    let app = f(id);
    if app == 0 || app & 3 != 0 { core::ptr::null_mut() } else { app as *mut core::ffi::c_void }
}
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
unsafe fn transition_duration(app:u32,event:u32)->u32 {
    let owner=TRANSITIONS.load(Ordering::Acquire);
    if owner!=0 { if let Some(h)=TRANSITION_HANDLER { return h(app,event,platform::motion_milliseconds().unwrap_or(0)); } }
    0
}
unsafe fn notify(app:u32,event:u32) {
    let duration=transition_duration(app,event);
    if event==2 && duration!=0 { start_transition(duration); }
}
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
    let id=app_id(app);
    f(app); notify(id,2);
    if let Some(slot)=callback_slot(app as u32) { APP_CALLBACKS[slot]=EMPTY_CALLBACKS; }
}
unsafe fn patch_app(id:u32) {
    if id <= 255 { return; }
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
    let duration=transition_duration(id,1);
    let valid_input = input == 0 || (input & 3 == 0 && ptr::read_volatile(input as *const u32) == 0x0CA46249);
    let valid_output = output == 0 || (output & 3 == 0 && ptr::read_volatile(output as *const u32) == 0x0CA462D9 && ptr::read_volatile((output + 4) as *const u32) == 0);
    if duration != 0 && arg == 0 && valid_input && valid_output {
        prepare_splash_context(input);
        if start_splash(id) {
            SPLASH_IN=[0x0CA46249,ptr::addr_of!(SPLASH_CONTEXT) as u32];
            SPLASH_OUT=[0x0CA462D9,0];
            DEFERRED_SHOW=Some((id,0));
            return 0;
        }
    }
    stock(id,arg,input,output)
}
unsafe fn install_table()->i32 {
    let slot=0x200EB688usize as *mut u32; let current=ptr::read_volatile(slot); if current==0{return -95;}
    if APP_HOOKED{return 0;} APP_TABLE_ORIGINAL=current;
    for i in 0..15 { APP_TABLE[i]=ptr::read_volatile((current as usize as *const u32).add(i)); }
    if APP_TABLE[6]==0{return -95;} APP_SHOW_ORIGINAL=APP_TABLE[6];
    APP_TABLE[6]=app_show as *const () as u32; ptr::write_volatile(slot,APP_TABLE.as_mut_ptr() as u32); APP_HOOKED=true;
    SPLASH_TIMER=platform::lv_timer_create(splash_timer,20,ptr::null_mut());
    0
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
    if !SPLASH_TIMER.is_null() { platform::lv_timer_del(SPLASH_TIMER); SPLASH_TIMER=ptr::null_mut(); }
    splash_cancel();
    ptr::write_volatile(0x200EB688usize as *mut u32,APP_TABLE_ORIGINAL);APP_SHOW_ORIGINAL=0;APP_HOOKED=false;0
}
pub extern "C" fn transitions(o:u32,h:Option<TransitionHandler>)->i32 { if !supported()||!transition_owner(o){return -95} unsafe { if h.is_some(){let rc=install_table();if rc<0{return rc} TRANSITION_HANDLER=h; TRANSITIONS.store(o,Ordering::Release)}else if TRANSITIONS.compare_exchange(o,0,Ordering::AcqRel,Ordering::Acquire).is_err(){return -16}else{TRANSITION_HANDLER=None;uninstall_table();} } 0 }
