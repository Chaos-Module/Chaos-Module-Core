//! Exercise the production transition controller with native frame completion,
//! GPU fences and live-object ownership represented explicitly.
#[path = "../core/src/transition_runtime.rs"]
mod runtime;
use runtime::{Backend, Runtime, Surface};
use std::collections::{HashMap, HashSet};
#[derive(Default)]
struct Mock {
    now: u32,
    top: u32,
    on: bool,
    ready: bool,
    next: u32,
    frames: HashMap<u32, (bool, bool, bool)>,
    shown: Vec<u32>,
    animations: Vec<(u32, bool)>,
    deleted: HashSet<u32>,
    freed: HashSet<u32>,
    log: Vec<&'static str>,
    idle: bool,
    fail: bool,
    opacity: Vec<u8>,
}
impl Mock {
    fn new() -> Self {
        Self {
            top: 16,
            on: true,
            idle: true,
            next: 100,
            ..Default::default()
        }
    }
    fn finish(&mut self, root: u32) {
        let frame = self.frames.get_mut(&root).unwrap();
        frame.0 = true;
        frame.1 = true;
    }
    fn latest(&self) -> u32 {
        self.next
    }
}
impl Backend for Mock {
    fn now(&mut self) -> u32 {
        self.now
    }
    fn screen_on(&mut self) -> bool {
        self.on
    }
    fn home(&mut self) -> bool {
        self.top == 16
    }
    fn front(&mut self, id: u32) -> bool {
        self.top == id
    }
    fn ready(&mut self, _: u32) -> bool {
        self.ready
    }
    fn create(&mut self, _: u32, closing: bool) -> Option<Surface> {
        if self.fail {
            return None;
        }
        self.next += 1;
        self.frames.insert(self.next, (false, false, true));
        if closing {
            self.log.push("capture-before-hide");
        }
        Some(Surface {
            object: self.next,
            parent: 1,
            snapshot: if closing { self.next + 1000 } else { 0 },
        })
    }
    fn live(&mut self, s: Surface) -> bool {
        self.frames[&s.object].2
    }
    fn drawn(&mut self, s: Surface) -> bool {
        self.frames[&s.object].0
    }
    fn completed(&mut self, s: Surface) -> bool {
        self.frames[&s.object].1
    }
    fn animate(&mut self, s: Surface, closing: bool, ctx: &[u32; 14]) {
        assert_eq!(ctx[11], 200);
        assert_eq!(ctx[12], 0);
        self.animations.push((s.object, closing));
    }
    fn fade(&mut self, s: Surface, opacity: u8) {
        assert!(self.live(s));
        self.opacity.push(opacity);
    }
    fn hide(&mut self, _: Surface) {
        self.log.push("hide-cover");
    }
    fn delete(&mut self, s: Surface) {
        assert!(self.deleted.insert(s.object), "double deletion");
        self.frames.get_mut(&s.object).unwrap().2 = false;
        self.log.push("delete-cover");
    }
    fn free(&mut self, s: Surface) {
        assert!(!self.live(s));
        assert!(self.freed.insert(s.object), "double free");
        self.log.push("free-snapshot");
    }
    fn fence(&mut self) -> bool {
        self.idle
    }
    fn show(&mut self, id: u32, ctx: &[u32; 14]) {
        assert_eq!(ctx[9], 168);
        self.shown.push(id);
        self.top = id;
    }
    fn animate_root(&mut self, id: u32, _: &[u32; 14]) {
        self.animations.push((id, false));
    }
}
fn context() -> [u32; 14] {
    let mut c = [0; 14];
    c[9] = 168;
    c[10] = 240;
    c[11] = 200;
    c
}
#[test]
fn fifty_launch_close_cycles_wait_for_first_frame_and_release_after_fence() {
    let mut r = Runtime::new();
    let mut b = Mock::new();
    for _ in 0..50 {
        b.top = 16;
        b.ready = false;
        assert!(r.open(&mut b, 300, context()));
        let open = b.latest();
        assert!(r.open(&mut b, 300, context()));
        assert_eq!(b.latest(), open);
        b.now += 240;
        r.tick(&mut b);
        assert!(r.owns(300));
        assert_ne!(b.top, 300);
        b.finish(open);
        r.tick(&mut b);
        assert_eq!(b.top, 300);
        b.now += 600;
        r.tick(&mut b);
        assert!(!b.deleted.contains(&open));
        b.ready = true;
        for _ in 0..3 {
            r.tick(&mut b);
        }
        b.now += 180;
        r.tick(&mut b);
        assert!(!r.owns(300));
        b.idle = false;
        r.tick(&mut b);
        assert!(!b.deleted.contains(&open));
        b.idle = true;
        r.tick(&mut b);
        assert!(b.deleted.contains(&open));
        assert!(!b.freed.contains(&open));
        r.tick(&mut b);
        assert!(b.freed.contains(&open));
        r.before_close(&mut b, 300, context());
        let close = b.latest();
        r.before_close(&mut b, 300, context());
        assert_eq!(b.latest(), close);
        b.log.push("stock-hide");
        b.top = 16;
        r.after_close(&mut b);
        assert_eq!(b.animations.last(), Some(&(close, true)));
        b.finish(close);
        r.tick(&mut b);
        r.tick(&mut b);
        r.tick(&mut b);
        assert!(b.freed.contains(&close));
    }
    assert_eq!(b.shown.len(), 50);
    assert_eq!(b.deleted.len(), 100);
    assert_eq!(b.freed.len(), 100);
}
#[test]
fn disabling_mid_animation_keeps_one_launch_and_waits_for_native_completion() {
    let mut r = Runtime::new();
    let mut b = Mock::new();
    assert!(r.open(&mut b, 300, context()));
    let cover = b.latest();
    r.stop(&mut b);
    assert_eq!(b.shown, vec![300]);
    assert!(!b.deleted.contains(&cover));
    r.stop(&mut b);
    assert_eq!(b.shown, vec![300]);
    b.finish(cover);
    r.tick(&mut b);
    r.tick(&mut b);
    assert!(b.freed.contains(&cover));
}
#[test]
fn missing_draw_notification_and_deleted_surface_preserve_launch() {
    for external_delete in [false, true] {
        let mut r = Runtime::new();
        let mut b = Mock::new();
        assert!(r.open(&mut b, 300, context()));
        let cover = b.latest();
        if external_delete {
            b.frames.get_mut(&cover).unwrap().2 = false;
        } else {
            b.now = 2001;
        }
        r.tick(&mut b);
        r.tick(&mut b);
        assert_eq!(b.shown, vec![300]);
    }
}
#[test]
fn leaving_front_cancels_cover_and_failed_snapshot_keeps_native_exit() {
    let mut r = Runtime::new();
    let mut b = Mock::new();
    assert!(r.open(&mut b, 300, context()));
    let cover = b.latest();
    b.finish(cover);
    b.now = 240;
    r.tick(&mut b);
    r.tick(&mut b);
    b.top = 16;
    r.tick(&mut b);
    assert!(!r.owns(300));
    r.tick(&mut b);
    r.tick(&mut b);
    b.top = 300;
    b.fail = true;
    r.before_close(&mut b, 300, context());
    b.top = 16;
    r.after_close(&mut b);
    assert!(!b.animations.iter().any(|(_, closing)| *closing));
}
#[test]
fn timestamp_wrap_and_second_request_do_not_reuse_a_live_surface() {
    let mut r = Runtime::new();
    let mut b = Mock::new();
    b.now = u32::MAX - 100;
    assert!(r.open(&mut b, 300, context()));
    let a = b.latest();
    b.finish(a);
    b.now = b.now.wrapping_add(240);
    r.tick(&mut b);
    assert_eq!(b.shown, vec![300]);
    b.top = 16;
    assert!(r.open(&mut b, 301, context()));
    assert_ne!(a, b.latest());
}

#[test]
fn stalled_native_completions_bound_resources_and_fallback_queue_runs_once() {
    let mut r = Runtime::new();
    let mut b = Mock::new();
    for id in 300..330 {
        b.top = 16;
        let accepted = r.open(&mut b, id, context());
        if !accepted {
            break;
        }
    }
    assert!(b.frames.len() <= 6);
    r.stop(&mut b);
    for root in b.frames.clone().keys() {
        b.finish(*root);
    }
    r.tick(&mut b);
    r.tick(&mut b);
    b.top = 350;
    b.ready = true;
    r.queue(350, context());
    r.queue(350, context());
    r.tick(&mut b);
    r.tick(&mut b);
    assert_eq!(b.animations.iter().filter(|(id, _)| *id == 350).count(), 1);
}
