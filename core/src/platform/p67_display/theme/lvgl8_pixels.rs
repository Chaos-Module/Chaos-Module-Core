// SPDX-License-Identifier: Apache-2.0
//! Portable pack pixel formats converted for N67's LVGL8 draw backend.
pub(super) fn decode(data: &[u8], out: &mut [u8]) -> Result<(), i32> {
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

// Header dimensions and pitch are bounded by the file reader before allocation.
pub(super) fn pack(buf: &mut [u8], w: usize, height: usize, bpp: usize, pitch: usize, pal: usize) {
    let line = w * bpp;
    if pitch != line {
        for y in 1..height {
            buf.copy_within(pal + y * pitch..pal + y * pitch + line, pal + y * line)
        }
    }
    if bpp == 3 {
        for i in (0..w * height).rev() {
            buf.copy_within(i * 3..i * 3 + 3, i * 4);
            buf[i * 4 + 3] = 255;
        }
    }
}
// Match both the resource group and the exact file stem, never just a basename.
pub(crate) fn rule(name: &[u8], rules: &[(&[u8], &[u8])]) -> Option<usize> {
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
