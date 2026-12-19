// SPDX-License-Identifier: Apache-2.0
//! .031 persists one 4-column grid across launcher activities. The editor
//! and labelled/list presentations have independent tables and writers.
pub(super) const SIZE: usize = 0xaf4;
pub(super) const BUTTON: u32 = 0x5c;
pub(super) const MODE: u32 = 0xadc;
pub(super) const SCROLL: u32 = 0xaec;
pub(super) const WORDS: usize = 3 * 7 * 4 * 2;
pub(super) fn table(mode: u32) -> Option<u32> {
    (mode == 1).then_some(0x80)
}

// Compare against the seven anchor points that the native constructor fits
// on the UI thread. Evaluate once at compile time; never do FP on callbacks.
const fn expected() -> [u32; WORDS] {
    let mut out = [0; WORDS];
    let mut col = 0;
    while col < 4 {
        let middle = [56., 163., 270., 376.][col];
        let edge = [71., 166., 267., 362.][col];
        let x = [edge, edge, middle, middle, middle, edge, edge];
        let outer = col == 0 || col == 3;
        let y = if outer {
            [20., 64., 152., 257., 362., 450., 489.]
        } else {
            [20., 59., 152., 257., 362., 455., 494.]
        };
        let reduced = if outer { 170.667 } else { 202.667 };
        let zoom = [0., reduced, 256.667, 256.667, 256.667, reduced, 0.];
        let mut row = 0;
        while row < 7 {
            let a = if row == 6 { 5 } else { row };
            let b = a + 1;
            let mut axis = 0;
            while axis < 3 {
                let pos = axis * 56 + row * 8 + col * 2;
                let values: [f32; 7] = if axis == 0 {
                    x
                } else if axis == 1 {
                    y
                } else {
                    zoom
                };
                let start = if axis == 2 { y[a] } else { 73. * a as f32 };
                let span = if axis == 2 { y[b] - y[a] } else { 73. };
                let slope = (values[b] - values[a]) / span;
                out[pos] = slope.to_bits();
                out[pos + 1] = (values[a] - start * slope).to_bits();
                axis += 1;
            }
            row += 1;
        }
        col += 1;
    }
    out
}
const STOCK: [u32; WORDS] = expected();
pub(super) unsafe fn stock(mode: u32, base: *const u32) -> bool {
    mode == 1
        && STOCK.iter().enumerate().all(|(i, &reference)| {
            let actual = base.add(i).read_volatile();
            actual & 0x7fff_ffff < 0x7f80_0000
                && (actual.abs_diff(reference) <= 128 || (reference == 0 && actual << 1 == 0))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_claim_foreign_or_editor_curves() {
        assert_eq!(table(1), Some(128));
        for mode in [0, 2, 3, 0x10001, 0x10002] {
            assert_eq!(table(mode), None);
        }
        assert_eq!(WORDS, 168);
        for pos in 0..WORDS {
            let mut actual = STOCK;
            assert!(unsafe { stock(1, actual.as_ptr()) });
            actual[pos] = f32::NAN.to_bits();
            assert!(!unsafe { stock(1, actual.as_ptr()) });
            actual[pos] = 999f32.to_bits();
            assert!(!unsafe { stock(1, actual.as_ptr()) });
        }
    }
}
