//! Bounded host-owned decoded image. The page must delete its UI tree before
//! releasing the pixels and descriptor; modules never receive these pointers.
use crate::{generated_symbols::SYMBOLS, platform};
use core::{ffi::c_void, mem, ptr};

// Ordinary files retain the smaller allocation. The capture limit covers
// one BGR frame plus the PNG encoder's single stored block per row.
const INPUT_LIMIT:usize=256*1024;
const CAPTURE_LIMIT: usize = if cfg!(feature="display-432x514") { 672*1024 } else { 512*1024 };
unsafe extern "C" fn allocate(length:u32)->*mut u8 {
    let call:unsafe extern "C" fn(u32,u32)->*mut u8=mem::transmute(SYMBOLS.user_memalign);
    call(32,length)
}
unsafe extern "C" fn release(pointer:*mut u8) {
    let call:unsafe extern "C" fn(*mut u8)=mem::transmute(SYMBOLS.user_free);
    if !pointer.is_null() {call(pointer);}
}
extern "C" {
    fn chaos_decode_image(input:*const u8,length:u32,width:*mut u32,height:*mut u32,
        allocate:unsafe extern "C" fn(u32)->*mut u8,release:unsafe extern "C" fn(*mut u8),error:*mut i32)->*mut u8;
}

pub(crate) struct Image {
    pub descriptor:*mut c_void,
    pub width:u32,
    pub height:u32,
    pixels:*mut u8,
}
impl Image {
    pub(crate) fn read(path:&[u8])->Result<Self,i32> {
        let limit=if cfg!(not(chaos_lvgl8)) &&
            (path.starts_with(b"chaos/media/chaos-") || path.starts_with(b"offlinelog/chaos-")) {
            CAPTURE_LIMIT
        }else{INPUT_LIMIT};
        unsafe {
            let input=allocate((limit+1) as u32);
            if input.is_null() {return Err(-12);}
            let bytes=core::slice::from_raw_parts_mut(input,limit+1);
            let read=platform::directory::read_cube_at(path,0,bytes);
            let mut width=0;let mut height=0;
            let mut error=-22;
            let pixels=match read {
                Ok(length) if length<=limit => chaos_decode_image(input,length as u32,&mut width,&mut height,allocate,release,&mut error),
                _=>ptr::null_mut(),
            };
            release(input);
            match read {Err(error)=>return Err(error),Ok(length) if length>limit=>return Err(-27),_=>{}}
            if pixels.is_null() {return Err(error);}
            let descriptor=allocate(24);
            if descriptor.is_null() {release(pixels);return Err(-12);}
            ptr::write_bytes(descriptor,0,24);
            #[cfg(chaos_lvgl8)]
            {
                descriptor.cast::<u32>().write(5 | width<<10 | height<<21);
                descriptor.add(4).cast::<u32>().write(width*height*4);
                descriptor.add(8).cast::<*mut u8>().write(pixels);
            }
            #[cfg(not(chaos_lvgl8))]
            {
                // Native ARGB8888 header matches the audited imagegen format.
                descriptor.write(0x19);descriptor.add(1).write(0x10);
                descriptor.add(4).cast::<u16>().write(width as u16);
                descriptor.add(6).cast::<u16>().write(height as u16);
                descriptor.add(8).cast::<u16>().write((width*4) as u16);
                descriptor.add(12).cast::<u32>().write(width*height*4);
                descriptor.add(16).cast::<*mut u8>().write(pixels);
            }
            Ok(Self {descriptor:descriptor.cast(),width,height,pixels})
        }
    }
}
impl Drop for Image {
    fn drop(&mut self) {unsafe {
        let invalidate:unsafe extern "C" fn(*const c_void)=mem::transmute(SYMBOLS.image_cache_drop);
        invalidate(self.descriptor);
        release(self.descriptor.cast());release(self.pixels);
    }}
}
