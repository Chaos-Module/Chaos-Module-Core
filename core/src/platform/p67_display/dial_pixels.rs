// SPDX-License-Identifier: Apache-2.0
//! Downsample a borrowed BGR888 dial. The last band can be two rows high.
pub(crate) fn sample<const W: usize, const H: usize>(
    bytes: &[u8],
    stride: usize,
    out: &mut [u32],
) -> bool {
    const { assert!(W > 0 && W % 4 == 0 && H > 0 && H % 2 == 0) };
    if stride < W * 3 || bytes.len() / stride < H || out.len() != W / 4 * H.div_ceil(4) {
        return false;
    }
    for (band, dest) in out.chunks_exact_mut(W / 4).enumerate() {
        let y = band * 4;
        let rows = (H - y).min(4);
        let shift = if rows == 4 { 4 } else { 3 };
        for (column, pixel) in dest.iter_mut().enumerate() {
            let mut r = 0;
            let mut g = 0;
            let mut b = 0;
            for dy in 0..rows {
                let start = (y + dy) * stride + column * 12;
                for rgb in bytes[start..start + 12].chunks_exact(3) {
                    b += rgb[0] as u32;
                    g += rgb[1] as u32;
                    r += rgb[2] as u32;
                }
            }
            let mean = |c: u32| (c + (1 << (shift - 1))) >> shift;
            *pixel = 0xff000000 | mean(r) << 16 | mean(g) << 8 | mean(b);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check<const W: usize, const H: usize>() {
        let stride = W * 3 + 16;
        let mut src = vec![255; stride * H];
        for y in 0..H {
            for x in 0..W {
                let pos = y * stride + x * 3;
                src[pos..pos + 3].copy_from_slice(&[x as u8, y as u8, 0x35]);
            }
        }
        let mut dst = vec![0; W / 4 * H.div_ceil(4)];
        assert!(!sample::<W, H>(&src, 3 * W - 1, &mut dst));
        assert!(!sample::<W, H>(&src[1..], stride, &mut dst));
        assert!(!sample::<W, H>(&src, stride, &mut dst[1..]));
        assert_eq!(dst, vec![0; dst.len()]);
        assert!(sample::<W, H>(&src, stride, &mut dst));
        for (i, &actual) in dst.iter().enumerate() {
            let x = (i % (W / 4)) * 4;
            let y = (i / (W / 4)) * 4;
            let mid_y = y + (H - y).min(4) / 2;
            assert_eq!(
                actual,
                0xff350000 | (mid_y as u8 as u32) << 8 | (x + 2) as u8 as u32
            );
        }
    }
    #[test]
    fn complete_tiles() {
        check::<336, 480>();
    }
    #[test]
    fn partial_last_row() {
        check::<432, 514>();
    }
}
