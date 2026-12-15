//! LVGL 9 indexed RLE. Runs span the palette and the padded pixel rows.
//! Check the whole compressed stream before letting a native widget decode it.
pub(super) fn validate(
    len: usize,
    decoded: usize,
    mut read: impl FnMut(usize, &mut [u8]) -> Result<(), i32>,
) -> Result<(), i32> {
    if len < 26 || decoded > 512 * 1024 - 12 {
        return Err(-22);
    }
    let mut h = [0; 12];
    read(12, &mut h)?;
    if h[..4] != 1u32.to_le_bytes()
        || h[4..8] != ((len - 24) as u32).to_le_bytes()
        || h[8..] != (decoded as u32).to_le_bytes()
    {
        return Err(-22);
    }
    let mut chunk = [0; 256];
    let (mut left, mut skip) = (decoded, 0usize);
    for start in (24..len).step_by(chunk.len()) {
        let n = (len - start).min(chunk.len());
        read(start, &mut chunk[..n])?;
        let mut i = skip;
        while i < n {
            let tag = chunk[i];
            let count = usize::from(tag & 127);
            if count == 0 || count > left {
                return Err(-22);
            }
            left -= count;
            i += 1 + if tag & 128 != 0 { count } else { 1 };
        }
        skip = i - n;
    }
    if skip == 0 && left == 0 { Ok(()) } else { Err(-22) }
}
