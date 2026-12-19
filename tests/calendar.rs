#![allow(dead_code,static_mut_refs)]
use std::sync::Mutex;
static LOCK:Mutex<()>=Mutex::new(());
mod generated_symbols {
    pub struct Symbols {pub calendar_localtime:usize,pub calendar_gmtime:usize,pub nuttx_ioctl:usize}
    pub static mut SYMBOLS:Symbols=Symbols {calendar_localtime:0,calendar_gmtime:0,nuttx_ioctl:0};
}
mod platform {
    pub const O_RDONLY:i32=1;
    pub unsafe fn realtime_seconds()->Option<i64> {Some(100000)}
    pub unsafe fn fs_open(_path:*const u8,_flags:i32,_mode:u32)->i32 {if super::OPEN_FAIL {-1}else{8}}
    pub unsafe fn fs_close(fd:i32)->i32 {assert_eq!(fd,8);0}
}
#[path="../core/src/platform/calendar.rs"] mod calendar;
static mut OPEN_FAIL:bool=false;
static mut INPUT:[i32;11]=[15,30,9,28,1,124,0,0,0,28800,0];
static mut WRITTEN:i64=0;
static mut COUNT:u32=0;
unsafe extern "C" fn local(_time:*const i64,out:*mut i32)->*mut i32 {std::ptr::copy_nonoverlapping(INPUT.as_ptr(),out,11);out}
unsafe extern "C" fn utc(time:*const i64,out:*mut i32)->*mut i32 {
    assert_eq!(time as usize%8,0);WRITTEN=*time;std::ptr::write_bytes(out,0,11);out
}
unsafe extern "C" fn ioctl(fd:i32,cmd:u32,arg:usize)->i32 {assert_eq!((fd,cmd),(8,0x1902));assert_eq!((arg as *const i32).read(),0);COUNT+=1;0}
fn initialize() {unsafe {
    generated_symbols::SYMBOLS=generated_symbols::Symbols {calendar_localtime:local as *const () as usize,calendar_gmtime:utc as *const () as usize,nuttx_ioctl:ioctl as *const () as usize};
    OPEN_FAIL=false;COUNT=0;INPUT=[15,30,9,28,1,124,0,0,0,28800,0];
}}
#[test] fn date_and_time_preserve_other_fields_and_validate() {
    let _guard=LOCK.lock().unwrap();initialize();
    assert_eq!(calendar::now().unwrap().year,2024);
    assert_eq!(calendar::set_date(2,29),0);unsafe {assert_eq!(WRITTEN,186400);}
    assert_eq!(calendar::set_date(3,1),0);unsafe {assert_eq!(WRITTEN,272800);}
    assert_eq!(calendar::set_date(2,30),-22);assert_eq!(calendar::set_time(24,0),-22);
    assert_eq!(calendar::set_time(0,0),0);unsafe {assert_eq!(WRITTEN,65785);assert_eq!(COUNT,3);}
    unsafe {INPUT[5]=123;}assert_eq!(calendar::set_date(2,29),-22);
    unsafe {OPEN_FAIL=true;}assert_eq!(calendar::set_time(1,0),-5);
}
#[test] fn gregorian_century_bounds() {
    assert_eq!(calendar::month_days(2000,2),29);assert_eq!(calendar::month_days(2100,2),28);
    assert_eq!(calendar::month_days(2024,0),0);assert_eq!(calendar::month_days(2024,12),31);
}
#[test] fn cold_boot_year_is_target_specific() {
    let _guard=LOCK.lock().unwrap();initialize();
    unsafe { INPUT=[0,0,8,31,11,99,5,364,0,28800,0]; }
    assert_eq!(calendar::now().map(|v|v.year),cfg!(chaos_p65).then_some(1999));
    if cfg!(chaos_p65) {
        assert_eq!(calendar::set_date(2,29),-22);
        assert_eq!(calendar::set_time(8,1),0);
        unsafe { assert_eq!(WRITTEN,100060); }
    }
    unsafe { INPUT[5]=98; }
    assert!(calendar::now().is_none());
}

#[test] fn setting_hhmm_resets_seconds_even_for_the_current_minute() {
    let _guard=LOCK.lock().unwrap();initialize();
    for second in [0,1,15,59] {
        unsafe {INPUT[0]=second;}
        assert_eq!(calendar::set_time(9,30),0);
        unsafe {assert_eq!(WRITTEN,100000-i64::from(second));}
        assert_eq!(calendar::set_time(23,59),0);
        unsafe {assert_eq!(WRITTEN,100000+14*3600+29*60-i64::from(second));}
    }
    assert_eq!(calendar::set_time(23,60),-22);
    unsafe {assert_eq!(COUNT,8);}
}
