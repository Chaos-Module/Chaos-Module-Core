//! The watch exposes MiSans by family and size. Cache one native reference
//! for each supported size for the lifetime of the resident UI module.
use core::{ffi::c_void, mem, ptr};

pub(super) unsafe fn get(create: usize, size: i32) -> *mut c_void {
    const SIZES: [i32; 7] = [20, 24, 26, 28, 32, 36, 40];
    static mut FONTS: [*mut c_void; SIZES.len()] = [ptr::null_mut(); SIZES.len()];
    let Some(index) = SIZES.iter().position(|&n| n == size) else {
        return ptr::null_mut();
    };
    if FONTS[index].is_null() {
        let font: unsafe extern "C" fn(*const u8, i32, u32) -> *mut c_void = mem::transmute(create);
        FONTS[index] = font(b"MiSans-Regular\0".as_ptr(), size, 0);
    }
    FONTS[index]
}
