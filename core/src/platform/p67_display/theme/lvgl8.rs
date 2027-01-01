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
fn decode(data: &[u8], out: &mut [u8]) -> Result<(), i32> {
    let (mut src, mut dst) = (0, 0);
    while src < data.len() {
        let code = data[src];
        src += 1;
        let n = (code & 127) as usize;
        if n == 0 {
            return Err(-22);
        }
        let row = out.get_mut(dst..dst + n).ok_or(-22)?;
        dst += n;
        if code & 128 == 0 {
            row.fill(*data.get(src).ok_or(-22)?);
            src += 1
        } else {
            row.copy_from_slice(data.get(src..src + n).ok_or(-22)?);
            src += n
        }
    }
    if dst == out.len() {
        Ok(())
    } else {
        Err(-22)
    }
}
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
    let buf = core::slice::from_raw_parts_mut((output.0 + 64) as *mut u8, bytes);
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
            decode(data, buf)?
        }
        _ => return Err(-22),
    }
    let line = w * bpp;
    if pitch != line {
        for y in 1..height {
            buf.copy_within(pal + y * pitch..pal + y * pitch + line, pal + y * line)
        }
    }
    if bpp == 3 {
        let expanded = core::slice::from_raw_parts_mut((output.0 + 64) as *mut u8, size);
        for i in (0..w * height).rev() {
            expanded.copy_within(i * 3..i * 3 + 3, i * 4);
            expanded[i * 4 + 3] = 255;
        }
    }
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

// Match both the resource group and the exact file stem, never just a basename.
pub(super) fn rule(name: &[u8], rules: &[(&[u8], &[u8])]) -> Option<usize> {
    let path = name.strip_prefix(b"S:/system/image/")?;
    let (group, stem) = path.split_at(path.iter().position(|&b| b == b'/')?);
    let stem = stem
        .strip_suffix(b".rle")
        .or_else(|| stem.strip_suffix(b".bin"))?;
    rules.iter().position(|&(key, _)| {
        let Some(rest) = key
            .strip_prefix(b"/resource/app/")
            .and_then(|s| s.strip_prefix(group))
            .and_then(|s| s.strip_suffix(b".bin"))
        else {
            return false;
        };
        rest == stem || rest.strip_prefix(b"/icon") == Some(stem)
    })
}
