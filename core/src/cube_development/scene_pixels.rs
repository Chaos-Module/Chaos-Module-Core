// SPDX-License-Identifier: Apache-2.0
//! Pixel-centre reconstruction of the dial and the button material.
//! The two output grids coincide at even screen coordinates.
pub const AREA: usize = 84 * 120;
pub const SCREEN: usize = AREA * 16;
pub const ATLAS: usize = AREA * 4;
const PAIR: u32 = 0x00ff00ff;

// Eighths are exact for a fourfold expansion offset by 1.5 display pixels.
// Interpolate pairs of independent byte channels in two 16-bit lanes. The
// largest lane before rounding is 255*64. Only round once for both axes.
#[inline(always)]
fn interpolate(a: u32, b: u32, c: u32, d: u32, u: u32, v: u32) -> u32 {
    let lanes = |shift: u32| {
        let pair = |p: u32| (p >> shift) & PAIR;
        let top = (8 - u) * pair(a) + u * pair(b);
        let bottom = (8 - u) * pair(c) + u * pair(d);
        (((8 - v) * top + v * bottom + 0x0020_0020) >> 6) & PAIR
    };
    lanes(0) | (lanes(8) << 8)
}

pub fn expand<const STEP: usize>(source: &[u32; AREA], dst: &mut [u32]) {
    debug_assert!(matches!(STEP, 1 | 2) && dst.len() == SCREEN / STEP / STEP);
    for (y, row) in dst.chunks_exact_mut(336 / STEP).enumerate() {
        let sy = (2 * y * STEP).saturating_sub(3).min(119 * 8);
        let upper = sy / 8 * 84;
        let lower = (upper + 84).min(AREA - 84);
        for (x, pixel) in row.iter_mut().enumerate() {
            let sx = (2 * x * STEP).saturating_sub(3).min(83 * 8);
            let left = sx / 8;
            let right = (left + 1).min(83);
            *pixel = interpolate(
                source[upper + left],
                source[upper + right],
                source[lower + left],
                source[lower + right],
                (sx & 7) as u32,
                (sy & 7) as u32,
            );
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sprite {
    pub w: usize,
    pub h: usize,
    pub scale: usize,
    radius: usize,
}
impl Sprite {
    pub fn new(w: i32, h: i32, radius: u32) -> Option<Self> {
        if !(16..=336).contains(&w) || !(16..=144).contains(&h) {
            return None;
        }
        let scale = if (w | h) & 1 == 0 { 2 } else { 1 };
        let (w, h) = (w as usize / scale, h as usize / scale);
        Some(Self {
            w,
            h,
            scale,
            radius: (radius as usize / scale).min(w.min(h) / 2),
        })
    }
    fn coverage(self, x: usize, y: usize) -> u32 {
        // Fold into one quadrant before evaluating the 16 subpixel centres.
        let x = x.min(self.w - 1 - x);
        let y = y.min(self.h - 1 - y);
        let r = self.radius;
        if x >= r || y >= r {
            return 255;
        }
        let mut count = 0;
        for i in [1, 3, 5, 7] {
            let dx = (r - x) * 8 - i;
            for j in [1, 3, 5, 7] {
                let dy = (r - y) * 8 - j;
                count += (dx * dx + dy * dy <= 64 * r * r) as u32;
            }
        }
        (count * 255 + 8) / 16
    }
    /// Preserve the precomputed alpha mask across scroll-only updates.
    pub fn paint(self, out: &mut [u32], atlas: &[u32; ATLAS], left: i32, top: i32, remask: bool) {
        debug_assert_eq!(out.len(), self.w * self.h);
        let opacity = atlas[0] >> 24;
        let index = |origin: i32, i: usize, max: i32| {
            (origin.saturating_add((i * self.scale) as i32) / 2).clamp(0, max) as usize
        };
        for (y, row) in out.chunks_exact_mut(self.w).enumerate() {
            let start = index(top, y, 239) * 168;
            for (x, px) in row.iter_mut().enumerate() {
                let alpha = if remask {
                    (self.coverage(x, y) * opacity + 127) / 255
                } else {
                    *px >> 24
                };
                let source = atlas[start + index(left, x, 167)];
                *px = match alpha {
                    0 => 0,
                    255 => source,
                    _ => {
                        let channel =
                            |shift: u32| (((source >> shift & 255) * alpha + 127) / 255) << shift;
                        alpha << 24 | channel(16) | channel(8) | channel(0)
                    }
                };
            }
        }
    }
}

/// s541 samples the middle scanline of each 4x4 tile and averages its
/// four horizontal pixels. The foreground is never part of this source.
pub fn strip(src: &[u32; SCREEN], x: usize, y: usize, dst: &mut [u32; 72 * 24]) {
    let (x, y) = (x.min(48), y.min(384));
    for (i, px) in dst.iter_mut().enumerate() {
        let begin = (y + 2 + 4 * (i / 72)) * 336 + x + 4 * (i % 72);
        let rgb = &src[begin..begin + 4];
        let rb = rgb.iter().map(|p| p & PAIR).sum::<u32>() >> 2 & PAIR;
        let g = rgb.iter().map(|p| p & 0xff00).sum::<u32>() >> 2 & 0xff00;
        *px = rb | g;
    }
}
