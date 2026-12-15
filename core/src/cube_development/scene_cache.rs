// SPDX-License-Identifier: Apache-2.0
//! Scene identity drives V3. An interval only limits a pending request.
//! A partially revealed live Launcher can also probe the underlying dial.
//! A held, unchanging scene backs off independently of the screen frame rate.
#[derive(Clone, Copy)]
pub(super) struct Cache {
    pub ready: bool,
    last: Option<u32>,
    moving: Option<u32>,
    pending: Option<u32>,
    cooldown: Option<u32>,
    refresh: bool,
    repeats: u8,
    id: u32,
    hash: u32,
}
impl Cache {
    pub const fn new() -> Self {
        Self {
            ready: false,
            last: None,
            moving: None,
            pending: None,
            cooldown: None,
            refresh: true,
            repeats: 0,
            id: 0,
            hash: 0,
        }
    }
    pub fn motion(&mut self, now: u32) {
        self.moving = Some(now);
        self.wake();
    }
    pub fn wake(&mut self) {
        self.repeats = 0;
        self.refresh = true;
    }
    pub fn settled(&self, now: u32) -> bool {
        self.moving.is_none_or(|t| now.wrapping_sub(t) >= 160)
    }
    pub fn expired(&mut self, now: u32) -> bool {
        if self.pending.is_some_and(|t| now.wrapping_sub(t) >= 1500) {
            self.pending = None;
            self.cooldown = Some(now);
            self.refresh = true;
            return true;
        }
        false
    }
    pub fn due(&mut self, now: u32, id: u32, period: u32, periodic: bool) -> bool {
        if !self.settled(now) || self.expired(now) {
            return false;
        }
        if let Some(t) = self.cooldown {
            if now.wrapping_sub(t) < 3000 {
                return false;
            }
            self.cooldown = None;
        }
        if self.ready
            && (period == 0
                || (!periodic && !self.refresh && self.id == id && self.pending.is_none()))
        {
            return false;
        }
        let wait = if self.pending.is_some() { 500 } else { period };
        if self.last.is_some_and(|t| now.wrapping_sub(t) < wait) {
            return false;
        }
        self.pending.get_or_insert(now);
        self.last = Some(now);
        true
    }
    pub fn live_due(&mut self, now: u32, id: u32, period: u32) -> bool {
        if !self.ready || period == 0 {
            return false;
        }
        // Only the probe backs off. Every exposed frame is still drawn at
        // its actual location. Never shorten a user-selected long interval.
        let wait = if self.id == id && !self.refresh {
            period.max((period << self.repeats).min(1000))
        } else {
            period
        };
        self.due(now, id, wait, true)
    }
    pub fn changed(&self, id: u32, hash: u32) -> bool {
        !self.ready || self.id != id || self.hash != hash
    }
    pub fn publish(&mut self, id: u32, hash: u32) {
        self.repeats = if self.changed(id, hash) {
            0
        } else {
            (self.repeats + 1).min(4)
        };
        self.ready = true;
        self.refresh = false;
        self.pending = None;
        self.id = id;
        self.hash = hash;
    }
}
pub(super) fn signature(frame: &[u32]) -> u32 {
    frame
        .iter()
        .fold(2166136261u32, |h, v| (h ^ v).wrapping_mul(16777619))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scenes_and_visible_glass_have_independent_clocks() {
        let (mut background, mut glass) = (Cache::new(), Cache::new());
        for t in (0..=1800).step_by(150) {
            let id = if t < 900 { 4 } else { 5 };
            assert_eq!(background.due(t, id, 600, false), t == 0 || t == 900);
            if matches!(t, 0 | 900) {
                background.publish(id, 22);
            }
            assert_eq!(glass.due(t, id, 300, true), t % 300 == 0);
            if t % 300 == 0 {
                glass.publish(id, 44);
            }
        }
        assert!(background.changed(5, 44) && !glass.changed(5, 44));
        background.wake();
        assert!(background.due(2000, 5, 600, false));
    }
    #[test]
    fn live_drag_tracks_changes_and_bounds_stationary_capture_cost() {
        let mut c = Cache::new();
        assert!(!c.live_due(0, 1, 100));
        assert!(c.due(0, 1, 100, false));
        c.publish(1, 10);
        for t in [100, 300, 700, 1500, 2500] {
            assert!(!c.live_due(t - 1, 1, 100));
            assert!(c.live_due(t, 1, 100));
            c.publish(1, 10);
        }
        assert!(c.live_due(2600, 2, 100));
        c.publish(2, 11);
        assert!(c.live_due(2700, 2, 100));
        c.publish(2, 12);
        assert!(!c.live_due(4000, 2, 5000));
        assert!(c.live_due(7700, 2, 5000));
        c.publish(2, 12);
        assert!(!c.live_due(9000, 2, 0));
        assert!(!c.due(9000, 2, 100, false));
    }
    #[test]
    fn frozen_is_independent_of_dial_and_wake() {
        let mut c = Cache::new();
        let mut src = [99; 84 * 120];
        assert!(c.due(0, 1, 0, true));
        c.publish(1, signature(&src));
        c.motion(30);
        c.wake();
        assert!(!c.due(1500, 2, 0, true));
        assert!(!c.changed(1, signature(&src)));
        src[84 * 120 - 1] ^= 1;
        assert!(c.changed(1, signature(&src)));
    }
    #[test]
    fn settle_wrap_and_bounded_failure_keep_last_publication() {
        let mut c = Cache::new();
        c.motion(u32::MAX - 36);
        assert!(!c.due(122, 0, 500, false));
        assert!(c.due(123, 0, 500, false));
        c.publish(0, 101);
        assert!(!c.due(622, 2, 500, false));
        for time in [623, 1123, 1623] {
            assert!(c.due(time, 2, 500, false));
        }
        assert!(!c.due(2123, 2, 500, false));
        assert!(c.ready && !c.changed(0, 101));
        assert!(!c.due(5122, 2, 500, false));
        assert!(c.due(5123, 2, 500, false));
        assert!(c.expired(6623));
        assert!(!c.due(6624, 2, 500, false));
    }
}
