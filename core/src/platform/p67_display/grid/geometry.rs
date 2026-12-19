//! Per-AP grid fields. The v4 icon at +8B4 belongs to the editor until
//! destruction. Its address must never be cleared as an animation count.
pub(super) const WORDS: usize = 126;
pub(super) const SIZE: usize = if cfg!(chaos_p67_v4) { 0x8f0 } else { 0x8bc };
pub(super) const BUTTON: u32 = if cfg!(chaos_p67_v4) { 0x7c } else { 0x5c };
pub(super) const MODE: u32 = if cfg!(chaos_p67_v4) { 0x8c0 } else { 0x89c };
pub(super) const SCROLL: u32 = if cfg!(chaos_p67_v4) { 0x8d0 } else { 0x8ac };
pub(super) const PENDING: u32 = if cfg!(chaos_p67_v4) { 0x8dc } else { 0x8b4 };

pub(super) fn table(mode: u32) -> Option<u32> {
    let start = if cfg!(chaos_p67_v4) { 0xa4 } else { 0x80 };
    match mode {
        1 => Some(start),
        0x10001 => Some(start + 126 * 4),
        _ => None,
    }
}

// Solver output is compared as IEEE words. Do not pull a soft-float solver
// into the Core. The firmware may round its coefficients by a few ULP.
#[cfg(not(chaos_p67_v4))]
fn cell(_mode: u32, j: usize) -> [f32; 6] {
    [0., [54., 168., 282.][j % 3], 112. / 73., -46., 0., 256.]
}

#[cfg(chaos_p67_v4)]
fn cell(mode: u32, j: usize) -> [f32; 6] {
    let col = j % 3;
    let x = [56., 168., 280.][col];
    if mode == 0x10001 {
        return [0., x, 104. / 73., -112., 0., 256.];
    }
    if j < 12 {
        return [0., x, 104. / 73., -48., 0., 256.];
    }
    // The lower three rows contract toward the centre in normal mode.
    if j < 15 {
        let (a, b) = [(6. / 73., 32.), (0., 168.), (-8. / 73., 312.)][col];
        [a, b, 80. / 73., 48., -1.6, 844.8]
    } else {
        let (a, b) = [(6. / 73., 32.), (0., 168.), (-4. / 73., 292.)][col];
        [a, b, 52. / 73., 188., -16. / 13., 679.38464]
    }
}

pub(super) unsafe fn stock(mode: u32, base: *const u32) -> bool {
    (0..21).all(|j| {
        cell(mode, j).into_iter().enumerate().all(|(k, value)| {
            let n = j * 2 + (k / 2) * 42 + k % 2;
            let v = core::ptr::read_volatile(base.add(n));
            let expected = value.to_bits();
            v & 0x7fff_ffff < 0x7f80_0000
                && (v.abs_diff(expected) <= 128 || (expected == 0 && v.wrapping_shl(1) == 0))
        })
    })
}
