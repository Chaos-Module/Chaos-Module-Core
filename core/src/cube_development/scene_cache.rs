//! Cadence and content identity are independent of the LVGL owner.
pub(super) struct Cache {
    pub ready: bool,
    last: Option<u32>,
    moving: Option<u32>,
    id: u32,
    hash: u32,
}
impl Cache {
    pub const fn new() -> Self {
        Self {
            ready: false,
            last: None,
            moving: None,
            id: 0,
            hash: 0,
        }
    }
    pub fn motion(&mut self, now: u32) {
        self.moving = Some(now);
    }
    pub fn settled(&self, now: u32) -> bool {
        self.moving.is_none_or(|t| now.wrapping_sub(t) >= 160)
    }
    pub fn due(&mut self, now: u32, id: u32, period: u32) -> bool {
        if !self.settled(now) {
            return false;
        }
        if self.ready
            && (period == 0
                || (self.id == id && self.last.is_some_and(|t| now.wrapping_sub(t) < period)))
        {
            return false;
        }
        if !self.ready && self.last.is_some_and(|t| now.wrapping_sub(t) < 500) {
            return false;
        }
        self.last = Some(now);
        true
    }
    pub fn changed(&self, id: u32, hash: u32) -> bool {
        !self.ready || self.id != id || self.hash != hash
    }
    pub fn publish(&mut self, id: u32, hash: u32) {
        self.ready = true;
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
    fn split_sampling() {
        let mut background = Cache::new();
        let mut buttons = Cache::new();
        for t in [0, 150, 300, 450, 600, 750, 900, 1050, 1200] {
            assert_eq!(background.due(t, 5, 600), t % 600 == 0);
            assert_eq!(buttons.due(t, 5, 300), t % 300 == 0);
            if t == 0 {
                background.publish(5, 22);
                buttons.publish(5, 22);
            }
        }
        buttons.publish(5, 44);
        assert!(!buttons.changed(5, 44) && background.changed(5, 44));
        assert!(buttons.due(1201, 6, 300) && background.due(1201, 6, 600));
    }
    #[test]
    fn static_and_live() {
        let mut c = Cache::new();
        let mut pixels = [0x112233; 84 * 120];
        assert!(c.due(10, 1, 500));
        c.publish(1, signature(&pixels));
        assert!(!c.due(500, 1, 500));
        assert!(c.due(510, 1, 500));
        assert!(!c.changed(1, signature(&pixels)));
        pixels[84 * 120 - 1] ^= 1;
        assert!(c.changed(1, signature(&pixels)));
        assert!(c.due(511, 2, 500));
        assert!(!c.due(12000, 2, 0));
    }
    #[test]
    fn settle_wrap_and_failed_frame() {
        let mut c = Cache::new();
        c.motion(u32::MAX - 36);
        assert!(!c.due(122, 0, 500));
        assert!(c.due(123, 0, 500));
        assert!(!c.due(622, 0, 500));
        assert!(c.due(623, 0, 500));
        c.publish(0, 101);
        assert!(!c.changed(0, 101));
    }
}
