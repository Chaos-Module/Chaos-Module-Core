// SPDX-License-Identifier: Apache-2.0
//! Exact .031 resource format. This is only for the adapter's read-only stock
//! assets. Theme uploads keep their own independent, stricter validator.
pub(crate) const MAX: usize = 1024 + 128 * 128;
const HEADER: usize = 12;

/// Some firmware resources encode one terminating zero after the I8 rows.
/// Accept exactly that sentinel, never copy it into the native descriptor.
pub(crate) fn decode(file: &[u8], w: u8, h: u8, out: &mut [u8]) -> bool {
    let expected = 1024 + usize::from(w) * usize::from(h);
    if w == 0
        || h == 0
        || expected > MAX
        || out.len() != expected
        || file.len() < HEADER
        || file[..2] != [0x19, 10]
        || file[4..12] != [w, 0, h, 0, w, 0, 0, 0]
    {
        return false;
    }
    if file[2..4] == [0, 0] && file.len() == HEADER + expected {
        out.copy_from_slice(&file[HEADER..]);
        return true;
    }
    if file[2..4] != [8, 0]
        || file.len() < 26
        || file[12..16] != 1u32.to_le_bytes()
        || file[16..20] != ((file.len() - 24) as u32).to_le_bytes()
    {
        return false;
    }
    let total = u32::from_le_bytes(file[20..24].try_into().unwrap()) as usize;
    if total != expected && total != expected + 1 {
        return false;
    }
    let mut src = &file[24..];
    let mut offset = 0;
    while let Some((&tag, body)) = src.split_first() {
        let count = usize::from(tag & 127);
        let bytes = if tag & 128 == 0 { 1 } else { count };
        if count == 0 || count > total - offset || body.len() < bytes {
            return false;
        }
        let end = offset + count;
        if end > expected && body[bytes - 1] != 0 {
            return false;
        }
        let dst = &mut out[offset..end.min(expected)];
        if tag & 128 == 0 {
            dst.fill(body[0]);
        } else {
            dst.copy_from_slice(&body[..dst.len()]);
        }
        offset = end;
        src = &body[bytes..];
    }
    offset == total
}

/// Only these two .031 status images have a baked black backdrop. The
/// remaining radio, headphone and flight indicators already carry alpha.
pub(crate) fn status_level(name: &[u8]) -> Option<u8> {
    if name.starts_with(b"phone_conn.bin\0") {
        Some(229)
    } else if name.starts_with(b"phone_disconn.bin\0") {
        Some(102)
    } else {
        None
    }
}

/// The neutral headers and empty state were rendered against black. Extract
/// their coverage so antialiased edges also admit the live background.
pub(crate) fn remove_black(payload: &mut [u8], white: u8) {
    if white == 0 || payload.len() < 1024 {
        return;
    }
    for pixel in payload[..1024].chunks_exact_mut(4) {
        if pixel[0] == pixel[1] && pixel[0] == pixel[2] && pixel[0] <= white {
            let alpha = (u32::from(pixel[3]) * u32::from(pixel[0]) + u32::from(white) / 2)
                / u32::from(white);
            pixel[..3].fill(white);
            pixel[3] = alpha as u8;
        }
    }
}

/// Stock controls bake a neutral glyph into a solid blue or grey circle. Recover
/// the glyph coverage before reducing only the native state fill. Preserve the
/// palette index raster so a DND toggle never moves its icon.
pub(crate) fn soften_tile(payload: &mut [u8], percent: u32) -> bool {
    if payload.len() != MAX || percent > 100 {
        return false;
    }
    let index = usize::from(payload[1024 + 64 * 128 + 12]);
    let fill: [u8; 4] = payload[4 * index..4 * index + 4].try_into().unwrap();
    if !matches!(fill, [34, 34, 34, 255] | [247, 122, 39, 255]) {
        return false;
    }
    // Disabled flight and mobile data controls use grey ink. Only inspect
    // the 256 palette entries, never the 16K pixels in the index raster.
    let ink = match payload[..1024]
        .chunks_exact(4)
        .filter(|p| p[3] == 255 && p[0] == p[1] && p[1] == p[2])
        .map(|p| p[0])
        .max()
    {
        Some(255) => 255u32,
        Some(102) if fill[2] == 34 => 102,
        _ => return false,
    };
    if percent == 100 {
        return true;
    }
    let span = ink - u32::from(fill[2]);
    let opacity = (percent * 255 + 50) / 100;
    for pixel in payload[..1024].chunks_exact_mut(4) {
        // Only the outside rim has native partial alpha. Its quantized
        // colour must not be mistaken for faint lettering at zero opacity.
        if pixel[3] < 255 {
            pixel[3] = ((u32::from(pixel[3]) * opacity + 127) / 255) as u8;
            continue;
        }
        // Red has the most headroom in both palettes.
        let delta = u32::from(pixel[2].saturating_sub(fill[2])).min(span);
        let glyph = (delta * 255 + span / 2) / span;
        let base = ((255 - glyph) * opacity + 127) / 255;
        let alpha = glyph + base;
        if alpha != 0 {
            for channel in 0..3 {
                let original = u32::from(pixel[channel]);
                let normalized =
                    (u32::from(fill[channel]) * (255 - glyph) + ink * glyph + 127) / 255;
                if normalized.abs_diff(original) <= 6 {
                    pixel[channel] =
                        ((u32::from(fill[channel]) * base + ink * glyph + alpha / 2) / alpha) as u8;
                }
            }
        }
        pixel[3] = alpha as u8;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(size: usize) -> Vec<u8> {
        let mut file = vec![25, 10, 8, 0, 2, 0, 2, 0, 2, 0, 0, 0];
        file.extend(1u32.to_le_bytes());
        file.extend(0u32.to_le_bytes());
        file.extend((size as u32).to_le_bytes());
        for _ in 0..8 {
            file.extend([127, 3]);
        }
        file.extend([8, 5, 0x84, 1, 2, 3, 4]);
        if size == 1029 {
            file.extend([1, 0]);
        }
        let n = (file.len() - 24) as u32;
        file[16..20].copy_from_slice(&n.to_le_bytes());
        file
    }
    #[test]
    fn exact_stream_preserves_guard_and_discards_only_a_zero_tail() {
        let mut buf = [0xaa; 1029];
        for n in [1028, 1029] {
            let file = sample(n);
            assert!(decode(&file, 2, 2, &mut buf[..1028]));
            assert_eq!(buf[1023..], [5, 1, 2, 3, 4, 0xaa]);
            for end in 0..file.len() {
                assert!(!decode(&file[..end], 2, 2, &mut buf[..1028]));
            }
        }
        let mut raw = vec![25, 10, 0, 0, 2, 0, 2, 0, 2, 0, 0, 0];
        raw.extend([9; 1028]);
        assert!(decode(&raw, 2, 2, &mut buf[..1028]));
        assert_eq!(buf[1027..], [9, 0xaa]);
    }
    #[test]
    fn bad_dimension_stride_end_and_run_lengths_are_rejected() {
        let file = sample(1029);
        for (offset, byte) in [
            (4, 3),
            (8, 4),
            (20, 6),
            (24, 0),
            (40, 15),
            (42, 0x87),
            (47, 2),
            (48, 1),
        ] {
            let mut bad = file.clone();
            bad[offset] = byte;
            assert!(!decode(&bad, 2, 2, &mut [0; 1028]), "offset {offset}");
        }
    }
    #[test]
    fn only_matted_phone_states_need_a_replacement() {
        assert_eq!(status_level(b"phone_conn.bin\0\0"), Some(229));
        assert_eq!(status_level(b"phone_disconn.bin\0"), Some(102));
        for other in [
            &b"earphone.bin\0"[..],
            b"air_mode_conn.bin\0",
            b"network_4g.bin\0",
            b"phone_conn.bin.bak\0",
            b"phone_conn.bin",
        ] {
            assert_eq!(status_level(other), None);
        }
    }
    #[test]
    fn disabled_glyph_keeps_its_ink_and_outer_rim_follows_the_fill() {
        let mut original = vec![0; MAX];
        original[..16].copy_from_slice(&[
            34, 34, 34, 255, 102, 102, 102, 255, 68, 68, 68, 255, 40, 40, 40, 32,
        ]);
        original[1024..1027].copy_from_slice(&[1, 2, 3]);
        for (percent, fill, rim) in [(0, 0, 0), (38, 97, 12), (100, 255, 32)] {
            let mut art = original.clone();
            assert!(soften_tile(&mut art, percent));
            assert_eq!(art[3], fill);
            assert_eq!(art[4..8], [102, 102, 102, 255]);
            assert_eq!(art[15], rim);
            assert_eq!(art[1024..], original[1024..]);
            if percent == 0 {
                assert_eq!(art[8..12], [102, 102, 102, 128]);
            } else if percent == 100 {
                assert_eq!(art, original);
            }
        }
        assert!(!soften_tile(&mut original, 101));
        original[4..8].fill(0);
        assert!(!soften_tile(&mut original, 38));
    }
    #[test]
    fn glyph_position_and_coverage_survive_both_states() {
        for fill in [[34, 34, 34, 255], [247, 122, 39, 255]] {
            let mut art = vec![0; MAX];
            art[4..8].copy_from_slice(&fill);
            art[8..12].fill(255);
            art[1024..].fill(1);
            art[1024 + 6413] = 2;
            let before = art[1024..].to_vec();
            assert!(soften_tile(&mut art, 38));
            assert_eq!(art[7], 97);
            assert_eq!(art[8..12], [255; 4]);
            assert_eq!(before, art[1024..]);
        }
        let mut pal = [0u8; 1024];
        pal[..8].copy_from_slice(&[0, 0, 0, 255, 51, 51, 51, 255]);
        remove_black(&mut pal, 102);
        assert_eq!(pal[..8], [102, 102, 102, 0, 102, 102, 102, 128]);
    }
}
