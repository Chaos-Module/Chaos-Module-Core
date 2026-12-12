#![allow(dead_code)]
mod platform {
 pub mod native_modules {pub unsafe fn spawn(_: &'static [u8],_:extern "C" fn(i32,*mut *mut u8)->i32)->i32 {1}pub fn delay(_:u32){}}
 pub mod terminal {
  pub fn intercept_interrupt()->bool {false}
  pub struct Session;
  impl Session {pub fn open()->Result<Self,i32>{Err(-5)}pub fn write(&self,_:&[u8])->i32{-11}pub fn read(&self,_:&mut [u8])->i32{-11}pub fn reap(self)->i32{0}pub fn interrupt(&self)->i32{0}}
 }
}
#[path="../core/src/terminal.rs"] mod terminal;
