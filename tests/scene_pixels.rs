// SPDX-License-Identifier: Apache-2.0
mod ui {
    pub const SCREEN_W: i32 = if cfg!(chaos_p65) { 432 } else { 336 };
    pub const SCREEN_H: i32 = if cfg!(chaos_p65) { 514 } else { 480 };
}
#[path = "../core/src/cube_development/scene_pixels.rs"]
mod pixels;
use pixels::*;
#[test]
fn full_image_matches_independent_pixel_centres_including_boundaries() {
    let src = std::array::from_fn(|i| 0x65000000 | ((i as u32).wrapping_mul(1712413) & 0xffffff));
    let mut full = vec![0; SCREEN];
    let mut atlas = vec![0; ATLAS];
    expand::<1>(&src, &mut full);
    expand::<2>(&src, &mut atlas);
    for y in 0..H {
        for x in 0..W {
            let u = ((x as f64 - 1.5) / 4.).clamp(0., (SAMPLE_W - 1) as f64);
            let v = ((y as f64 - 1.5) / 4.).clamp(0., (SAMPLE_H - 1) as f64);
            let val = |xx: f64, yy: f64, c: u32| {
                ((src[xx as usize + SAMPLE_W * yy as usize] >> c) & 255) as f64
            };
            for c in [0, 8, 16, 24] {
                let mix = |yy| {
                    val(u.floor(), yy, c) * (1. - u.fract()) + val(u.ceil(), yy, c) * u.fract()
                };
                let result = mix(v.floor()) * (1. - v.fract()) + mix(v.ceil()) * v.fract();
                assert_eq!((full[y * W + x] >> c) & 255, result.round() as u32);
            }
            if x % 2 == 0 && y % 2 == 0 {
                assert_eq!(atlas[y / 2 * (W / 2) + x / 2], full[y * W + x]);
            }
        }
    }
}
#[test]
fn half_and_native_sprites_scroll_without_losing_mask() {
    let mut atlas = [0xbf_ff_80_40; ATLAS];
    let even = Sprite::new(156, 128, 36).unwrap();
    assert_eq!((even.w, even.h, even.scale), (78, 64, 2));
    assert_eq!(Sprite::new(155, 128, 36).unwrap().scale, 1);
    assert!(Sprite::new(W as i32 + 1, 128, 0).is_none());
    let mut dest = vec![0; even.w * even.h];
    even.paint(&mut dest, &atlas, 10, 10, true);
    assert_eq!(dest[0], 0);
    assert_eq!(dest[39], 0xbf_bf_60_30);
    assert!(dest.iter().any(|v| (1..191).contains(&(v >> 24))));
    let masks: Vec<_> = dest.iter().map(|v| v >> 24).collect();
    atlas[ATLAS - 1] = 0xbf_00_00_ff;
    even.paint(&mut dest, &atlas, 1000, 1000, false);
    assert_eq!(dest[39], 0xbf_00_00_bf);
    assert!(dest.iter().zip(masks).all(|(v, m)| v >> 24 == m));
}
#[test]
fn strip_is_horizontal_four_sample_mean_in_the_last_valid_rectangle() {
    let mut pixels = vec![0; SCREEN];
    for (i, p) in pixels.iter_mut().enumerate() {
        *p = 0xff030000 | (i / W % 256) as u32 * 256 | (i % W % 256) as u32;
    }
    let mut out = [0; 72 * 24];
    strip(pixels.as_slice().try_into().unwrap(), W - 288, H - 94, &mut out);
    if cfg!(chaos_p65) {
        assert_eq!((AREA, ATLAS, SCREEN), (108 * 129, 216 * 257, 432 * 514));
        assert_eq!(out[0], 0x03a491);
        assert_eq!(out[1727], 0x0300ad);
    } else {
        assert_eq!(out[0], 0x038231);
        assert_eq!(out[1727], 0x03de4d);
    }
}
