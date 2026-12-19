//! Convert uORB gyro angular velocity to hundredths of a pixel.
//! Decode IEEE 754 with integers so this freestanding module needs no FPU ABI.
pub fn axis(bits: u32, ms: u32) -> Option<i32> {
    let exponent = (bits >> 23) & 255;
    if exponent > 132 || ms > 160 {
        return None;
    }
    if exponent < 117 {
        return Some(0);
    }
    let mantissa = 0x800000 | (bits & 0x7fffff);
    // Keep 19 significant bits. Even at 160ms the product fits a u32.
    let pixels = (((mantissa >> 5) * 42 * ms) >> (145 - exponent)) as i32;
    Some(if bits >> 31 == 0 { pixels } else { -pixels })
}

pub fn point(direction: u32, x: i32, y: i32, elapsed: u32) -> (i32, i32, bool) {
    let t = elapsed.min(300) as i32;
    let (w, h) = (chaos_ui::THEME.screen_w / 2, chaos_ui::THEME.screen_h / 2);
    match direction {
        1 => (x, y, elapsed < 60),
        2 => (w + w / 2 - w * t / 300, y, t < 300),
        3 => (w - w / 2 + w * t / 300, y, t < 300),
        4 => (x, h + h / 2 - h * t / 300, t < 300),
        5 => (x, h - h / 2 + h * t / 300, t < 300),
        _ => (x, y, false),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn angular_units() {
        assert_eq!(axis(1f32.to_bits(), 20), Some(840));
        assert_eq!(axis((-0.5f32).to_bits(), 20), Some(-420));
        assert_eq!(axis(f32::NAN.to_bits(), 20), None);
        assert_eq!(axis(1f32.to_bits(), 161), None);
    }
    #[test]
    fn directions() {
        let (w, h) = (chaos_ui::THEME.screen_w / 2, chaos_ui::THEME.screen_h / 2);
        for (direction, dx, dy) in [(2, -w, 0), (3, w, 0), (4, 0, -h), (5, 0, h)] {
            let (x, y, down) = point(direction, w, h, 0);
            assert!(down);
            assert_eq!(point(direction, w, h, 300), (x + dx, y + dy, false));
        }
        assert_eq!(point(1, 129, 47, 59), (129, 47, true));
        assert!(!point(1, 129, 47, 60).2);
    }
}
