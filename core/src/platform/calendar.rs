//! Native RTC and local calendar boundary, shared by exact-target adapters.
use crate::{generated_symbols::SYMBOLS,platform};
#[repr(C)]
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct DateTime { pub year:u32,pub month:u32,pub day:u32,pub hour:u32,pub minute:u32,pub second:u32 }
type Convert=unsafe extern "C" fn(*const i64,*mut i32)->*mut i32;
fn tm(epoch:i64,local:bool)->Option<[i32;11]> {
    let call:Convert=unsafe {core::mem::transmute(if local {SYMBOLS.calendar_localtime}else{SYMBOLS.calendar_gmtime})};
    let mut result=[0;11];
    if unsafe {call(&epoch,result.as_mut_ptr())}.is_null() {None}else{Some(result)}
}
pub(super) fn snapshot()->Option<(i64,DateTime)> {
    let epoch=unsafe {platform::realtime_seconds()}?;
    let fields=tm(epoch,true)?;
    let out=DateTime {year:(fields[5]+1900) as u32,month:(fields[4]+1) as u32,day:fields[3] as u32,
        hour:fields[2] as u32,minute:fields[1] as u32,second:fields[0] as u32};
    if valid(out) {Some((epoch,out))}else{None}
}
pub fn now()->Option<DateTime> {snapshot().map(|(_,date)|date)}
pub fn month_days(year:u32,month:u32)->u32 {
    match month {1|3|5|7|8|10|12=>31,4|6|9|11=>30,2=>if year%4==0 && (year%100!=0 || year%400==0) {29}else{28},_=>0}
}
// The .031 and .190 RTC starts at 1999-12-31 UTC on an unsynchronised cold boot.
// Preserve that local year when editing only the month/day or hour/minute.
const FIRST_YEAR: u32 = if cfg!(any(chaos_p65, chaos_n67)) { 1999 } else { 2000 };
fn valid(v:DateTime)->bool {(FIRST_YEAR..=2099).contains(&v.year) && (1..=12).contains(&v.month)
    && (1..=month_days(v.year,v.month)).contains(&v.day) && v.hour<24 && v.minute<60 && v.second<60}
fn ordinal(year:u32,month:u32,day:u32)->i64 {
    let mut days=i64::from(day)-1;
    for m in 1..month {days+=i64::from(month_days(year,m));}days
}
fn write_epoch(epoch:i64)->i32 {
    let Some(mut fields)=tm(epoch,false) else{return -5;};
    let fd=unsafe {platform::fs_open(b"/dev/rtc0\0".as_ptr(),platform::O_RDONLY,0)};
    if fd<0 {return -5;}
    let call:unsafe extern "C" fn(i32,u32,usize)->i32=unsafe {core::mem::transmute(SYMBOLS.nuttx_ioctl)};
    let status=unsafe {call(fd,0x1902,fields.as_mut_ptr() as usize)};
    let closed=unsafe {platform::fs_close(fd)};
    if status<0 {status}else if closed!=0 {-5}else{0}
}
/// Change only month/day in the current local year. Re-read immediately before
/// commit so time spent in the keyboard does not rewind the clock.
pub fn set_date(month:u32,day:u32)->i32 {
    let Some((epoch,current))=snapshot() else{return -5;};
    let desired=DateTime {month,day,..current};if !valid(desired) {return -22;}
    let delta=ordinal(current.year,month,day)-ordinal(current.year,current.month,current.day);
    write_epoch(epoch+delta*86400)
}
/// HHMM selects the start of a minute on the current local date.
pub fn set_time(hour:u32,minute:u32)->i32 {
    let Some((epoch,current))=snapshot() else{return -5;};
    if hour>=24 || minute>=60 {return -22;}
    let delta=(i64::from(hour)-i64::from(current.hour))*3600+(i64::from(minute)-i64::from(current.minute))*60;
    write_epoch(epoch+delta-i64::from(current.second))
}

// GNSS uses UTC epoch seconds end-to-end. Apply local offsets only to preview.
#[cfg(chaos_application_service)]
pub(crate) fn gnss_local(epoch:i64)->Option<DateTime> {
    let fields=tm(epoch,true)?;
    let out=DateTime {year:(fields[5]+1900) as u32,month:(fields[4]+1) as u32,day:fields[3] as u32,
        hour:fields[2] as u32,minute:fields[1] as u32,second:fields[0] as u32};
    valid(out).then_some(out)
}
#[cfg(chaos_application_service)]
pub(crate) fn gnss_write(epoch:i64)->i32 {
    if !(1_704_067_200..4_102_444_800).contains(&epoch) {return -22}
    write_epoch(epoch)
}
