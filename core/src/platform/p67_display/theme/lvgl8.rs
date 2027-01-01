// SPDX-License-Identifier: Apache-2.0
//! Keep the portable pack unchanged. One native descriptor owns a compact,
//! tightly packed copy for the lifetime of the mounted LVGL8 image.
use super::{super::home, play::File, S};
use core::{mem::transmute, ptr};
struct Allocation(u32);
impl Drop for Allocation {
    fn drop(&mut self) {
        unsafe {
            if self.0 != 0 {
                let free: unsafe extern "C" fn(u32) = transmute(S.user_free);
                free(self.0)
            }
        }
    }
}
unsafe fn allocate(n: usize) -> Result<Allocation, i32> {
    let alloc: unsafe extern "C" fn(u32, usize) -> u32 = transmute(S.user_memalign);
    let p = alloc(64, n);
    if p == 0 {
        Err(-12)
    } else {
        Ok(Allocation(p))
    }
}
pub(super) unsafe fn release(p: u32) {
    if p != 0 {
        home::drop_image(p);
        drop(Allocation(p))
    }
}
#[path = "lvgl8_pixels.rs"]
mod pixels;
pub(super) use pixels::rule;
pub(super) unsafe fn convert(path: &[u8]) -> Result<u32, i32> {
    let f = File::open(path)?;
    let mut h = [0; 12];
    f.read(0, &mut h)?;
    let w = u16::from_le_bytes([h[4], h[5]]) as usize;
    let height = u16::from_le_bytes([h[6], h[7]]) as usize;
    let pitch = u32::from_le_bytes(h[8..12].try_into().unwrap()) as usize;
    let (bpp, pal, cf) = match h[1] {
        10 => (1, 1024, 10),
        15 => (3, 0, 5),
        16 => (4, 0, 5),
        _ => return Err(-22),
    };
    if h[0] != 25
        || !(1..=336).contains(&w)
        || !(1..=480).contains(&height)
        || !(w * bpp..=w * bpp + 64).contains(&pitch)
    {
        return Err(-22);
    }
    let bytes = pal + pitch * height;
    let size = pal + w * height * if bpp == 3 { 4 } else { bpp };
    let output = allocate(64 + bytes.max(size))?;
    let data_out = core::slice::from_raw_parts_mut((output.0 + 64) as *mut u8, bytes.max(size));
    let buf = &mut data_out[..bytes];
    match h[2..4] {
        [0, 0] if f.len()? == bytes + 12 => f.read(12, buf)?,
        [8, 0] if cf == 10 => {
            let n = f.len()?;
            if !(26..=524288).contains(&n) {
                return Err(-22);
            }
            let src = allocate(n - 24)?;
            let data = core::slice::from_raw_parts_mut(src.0 as *mut u8, n - 24);
            f.read(24, data)?;
            pixels::decode(data, buf)?
        }
        _ => return Err(-22),
    }
    pixels::pack(data_out, w, height, bpp, pitch, pal);
    let d = output.0 as *mut [u32; 3];
    ptr::write(
        d,
        [
            cf | (w as u32) << 10 | (height as u32) << 21,
            size as u32,
            output.0 + 64,
        ],
    );
    home::clean(d);
    let p = output.0;
    core::mem::forget(output);
    Ok(p)
}
