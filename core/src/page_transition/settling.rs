//! Keep the shared navigation spring until the last tenth of the screen.
//! Finish at zero speed without cutting several visible pixels off its tail.
use chaos_ui::{
    motion::{Mode, Preset, Spring, ONE},
    THEME,
};

/// Return true when the owner may retire the outgoing page. On a regular
/// cadence, keep the final paint free of widget tree destruction. A timer
/// that slept through the transition can complete immediately.
pub(crate) fn advance(spring: &mut Spring, preset: Preset, elapsed: u32) -> bool {
    if !spring.active() {
        return true;
    }
    if elapsed >= 1_000 {
        spring.finish();
        return true;
    }
    // Bound the handoff error if a display interval straddles the last tenth.
    let mut remaining = elapsed;
    while remaining != 0 && spring.active() {
        let dt = remaining.min(16);
        remaining -= dt;
        if !brake(spring, preset, dt) {
            spring.advance(dt);
        }
        let d = spring.target() - spring.value();
        // All three drawing channels now round to their exact endpoints.
        // A fast fling can also run past the viewport. Never bounce it back.
        if d.abs() * THEME.screen_w < ONE / 2 || !(0..=ONE).contains(&spring.value()) {
            spring.finish();
        }
    }
    !spring.active() && elapsed >= preset.duration_ms() / 2
}

fn brake(spring: &mut Spring, preset: Preset, dt: u32) -> bool {
    let target = spring.target();
    let d = target - spring.value();
    let v = spring.velocity() as i32;
    if d == 0 || d.abs() > ONE / 10 || d.signum() != v.signum() {
        return false;
    }
    // Constant deceleration from the actual spring velocity. T = 2d / v.
    // A new drag or reversal can start near the endpoint with almost no
    // speed. Let the spring accelerate first instead of stretching the tail.
    let speed = v.unsigned_abs();
    let ms = (2_000 * d.unsigned_abs() + speed / 2) / speed;
    if ms > preset.duration_ms() * 9 / 16 {
        return false;
    }
    if dt >= ms {
        spring.finish();
        return true;
    }
    // d(t) = d * (1 - t/T)^2. The bounds above keep all math on native
    // 32-bit words. Publish both values for interruption at any sample.
    let left = (ms - dt) as i32;
    let total = ms as i32;
    let distance = (d.abs() * left * left + total * total / 2) / (total * total);
    spring.follow(target - d.signum() * distance, v * left / total);
    spring.retarget(target, preset, Mode::Full);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use chaos_ui::PagePush;

    fn distance(s: &Spring) -> i32 {
        let at = PagePush::at(s.value());
        let end = PagePush::at(s.target());
        (at.foreground_x - end.foreground_x).abs()
    }

    #[test]
    fn both_directions_paint_the_last_pixel_before_retirement() {
        for target in [0, ONE] {
            for dt in [15, 16, 20, 30] {
                let preset = Preset::Navigation;
                let mut s = Spring::new(ONE - target);
                s.retarget(target, preset, Mode::Full);
                let mut previous = THEME.screen_w;
                let mut delta = previous;
                let mut elapsed = 0;
                while s.active() {
                    assert!(!advance(&mut s, preset, dt));
                    let left = distance(&s);
                    assert!(left <= previous);
                    if previous <= 25 {
                        assert!(previous - left <= delta + 1, "tail sped up at {previous}px");
                    }
                    delta = previous - left;
                    previous = left;
                    elapsed += dt;
                    assert!(elapsed <= 440);
                }
                assert_eq!(previous, 0);
                assert!(delta <= if dt <= 16 { 1 } else { 2 });
                assert!(advance(&mut s, preset, dt));
                assert!((375..=425).contains(&elapsed));
            }
        }
    }

    #[test]
    fn irregular_samples_preserve_the_shared_spring_until_the_tail() {
        for preset in [Preset::Navigation, Preset::Release] {
            for target in [0, ONE] {
                let mut s = Spring::new(ONE - target);
                s.retarget(target, preset, Mode::Full);
                for dt in [
                    16, 0, 15, 17, 16, 15, 19, 29, 31, 17, 16, 18, 33, 15, 15, 20, 15, 16, 23, 19,
                    34, 15, 15, 20, 15, 16, 15,
                ] {
                    let before = distance(&s);
                    let mut reference = s;
                    reference.advance(dt);
                    if advance(&mut s, preset, dt) {
                        break;
                    }
                    if distance(&reference) > THEME.screen_w / 10 {
                        assert_eq!(s.value(), reference.value());
                        assert_eq!(s.velocity(), reference.velocity());
                    }
                    assert!(distance(&s) <= before);
                }
                assert_eq!(s.value(), target);
            }
        }
    }

    #[test]
    fn near_edge_gestures_can_reverse_and_fling_without_overshoot() {
        for target in [0, ONE] {
            for velocity in [0, ONE / 2, 4 * ONE] {
                let mut s = Spring::new(0);
                let sign = if target == 0 { -1 } else { 1 };
                s.follow(target - sign * ONE / 32, sign * velocity);
                s.retarget(target, Preset::Release, Mode::Full);
                for _ in 0..3 {
                    let before = distance(&s);
                    advance(&mut s, Preset::Release, 15);
                    assert!(distance(&s) <= before && (0..=ONE).contains(&s.value()));
                }
                let pose = s.value();
                s.follow(pose, 0);
                s.retarget(ONE - target, Preset::Release, Mode::Full);
                assert!(!advance(&mut s, Preset::Release, 0));
                assert_eq!(s.value(), pose);
                assert!(!advance(&mut s, Preset::Release, 15));
                assert!((pose - s.value()) * sign > 0);
                assert!(advance(&mut s, Preset::Release, 4_000));
                assert_eq!(s.value(), ONE - target);
            }
        }
    }
}
