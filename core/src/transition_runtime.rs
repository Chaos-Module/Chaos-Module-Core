//! Owned application transition state. All native operations are supplied by
//! the exact-target backend. Call only from the UI task.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Surface {
    pub object: u32,
    pub parent: u32,
    pub snapshot: u32,
}

pub trait Backend {
    fn now(&mut self) -> u32;
    fn screen_on(&mut self) -> bool;
    fn home(&mut self) -> bool;
    fn front(&mut self, id: u32) -> bool;
    fn ready(&mut self, id: u32) -> bool;
    fn create(&mut self, id: u32, closing: bool) -> Option<Surface>;
    fn live(&mut self, s: Surface) -> bool;
    fn drawn(&mut self, s: Surface) -> bool;
    fn completed(&mut self, s: Surface) -> bool;
    fn animate(&mut self, s: Surface, closing: bool, context: &[u32; 14]);
    fn fade(&mut self, s: Surface, opacity: u8);
    fn hide(&mut self, s: Surface);
    fn delete(&mut self, s: Surface);
    fn free(&mut self, s: Surface);
    fn fence(&mut self) -> bool;
    fn show(&mut self, id: u32, context: &[u32; 14]);
    fn animate_root(&mut self, id: u32, context: &[u32; 14]);
}
#[derive(Clone, Copy)]
struct Opening {
    id: u32,
    surface: Surface,
    context: [u32; 14],
    requested: u32,
    submitted: bool,
    seen: bool,
    ready: u8,
    fade: Option<u32>,
}
#[derive(Clone, Copy)]
struct Closing {
    id: u32,
    surface: Surface,
    context: [u32; 14],
    requested: u32,
    started: bool,
}
#[derive(Clone, Copy)]
struct Retiring {
    surface: Surface,
    native: bool,
    deleted: bool,
}
pub struct Runtime {
    opening: Option<Opening>,
    closing: Option<Closing>,
    retired: [Option<Retiring>; 6],
    pending: Option<(u32, [u32; 14], u8)>,
    closing_guard: bool,
}
impl Runtime {
    pub const fn new() -> Self {
        Self {
            opening: None,
            closing: None,
            retired: [None; 6],
            pending: None,
            closing_guard: false,
        }
    }
    fn room(&self) -> bool {
        self.retired.iter().filter(|s| s.is_none()).count() >= 2
    }
    pub fn owns(&self, id: u32) -> bool {
        self.opening.is_some_and(|s| s.id == id)
    }
    fn retire(&mut self, b: &mut impl Backend, s: Surface, native: bool) {
        // Admission reserves retirement capacity before creating any surface.
        let slot = self
            .retired
            .iter_mut()
            .find(|slot| slot.is_none())
            .expect("retirement reservation");
        if b.live(s) {
            b.hide(s);
        }
        *slot = Some(Retiring {
            surface: s,
            native,
            deleted: false,
        });
    }
    pub fn collect(&mut self, b: &mut impl Backend) {
        if self.retired.iter().all(Option::is_none) || !b.fence() {
            return;
        }
        for slot in &mut self.retired {
            let Some(mut item) = *slot else {
                continue;
            };
            if item.native && !b.completed(item.surface) && b.live(item.surface) {
                continue;
            }
            if !item.deleted {
                if b.live(item.surface) {
                    b.delete(item.surface);
                }
                // Deleting the object can invalidate cached draw tasks. Retire
                // the image only after a subsequent successful frame fence.
                item.deleted = true;
                *slot = Some(item);
            } else {
                b.free(item.surface);
                *slot = None;
            }
        }
    }
    pub fn cancel_open(&mut self, b: &mut impl Backend, deliver: bool) {
        if let Some(mut open) = self.opening.take() {
            if deliver && !open.submitted {
                open.submitted = true;
                b.show(open.id, &open.context);
            }
            self.retire(b, open.surface, true);
        }
        self.pending = None;
    }
    pub fn cancel_close(&mut self, b: &mut impl Backend) {
        if let Some(close) = self.closing.take() {
            self.retire(b, close.surface, close.started);
        }
    }
    pub fn open(&mut self, b: &mut impl Backend, id: u32, context: [u32; 14]) -> bool {
        if self.owns(id) {
            return true;
        }
        if !b.screen_on() || !b.home() || !self.room() {
            return false;
        }
        self.cancel_open(b, true);
        self.cancel_close(b);
        if !self.room() {
            return false;
        }
        let Some(surface) = b.create(id, false) else {
            return false;
        };
        let now = b.now();
        self.opening = Some(Opening {
            id,
            surface,
            context,
            requested: now,
            submitted: false,
            seen: false,
            ready: 0,
            fade: None,
        });
        b.animate(surface, false, &context);
        true
    }
    pub fn queue(&mut self, id: u32, context: [u32; 14]) {
        if !self.owns(id) {
            self.pending = Some((id, context, 20));
        }
    }
    pub fn before_close(&mut self, b: &mut impl Backend, id: u32, context: [u32; 14]) {
        if self.closing_guard
            || self.owns(id)
            || self.closing.is_some_and(|s| s.id == id)
            || !b.screen_on()
            || (!b.front(id) && !b.home())
            || !self.room()
        {
            return;
        }
        self.closing_guard = true;
        self.cancel_close(b);
        if let Some(surface) = b.create(id, true) {
            let requested = b.now();
            self.closing = Some(Closing {
                id,
                surface,
                context,
                requested,
                started: false,
            });
        }
        self.closing_guard = false;
    }
    pub fn after_close(&mut self, b: &mut impl Backend) {
        let Some(mut close) = self.closing.take() else {
            return;
        };
        let expired = b.now().wrapping_sub(close.requested) >= 1500;
        if !b.screen_on() || !b.live(close.surface) || expired {
            self.retire(b, close.surface, close.started);
            return;
        }
        if close.started {
            if b.completed(close.surface) || !b.home() {
                self.retire(b, close.surface, true);
                return;
            }
        } else if b.home() {
            close.started = true;
            b.animate(close.surface, true, &close.context);
        } else if !b.front(close.id) {
            self.retire(b, close.surface, false);
            return;
        }
        self.closing = Some(close);
    }
    pub fn stop(&mut self, b: &mut impl Backend) {
        self.cancel_open(b, true);
        self.cancel_close(b);
        self.collect(b);
    }
    pub fn tick(&mut self, b: &mut impl Backend) {
        self.collect(b);
        self.after_close(b);
        if let Some(mut open) = self.opening.take() {
            let elapsed = b.now().wrapping_sub(open.requested);
            if !b.live(open.surface) || !b.screen_on() || elapsed >= 10000 {
                if !open.submitted {
                    b.show(open.id, &open.context);
                }
                self.retire(b, open.surface, true);
                return;
            }
            if !open.submitted {
                if !b.home() || (!b.drawn(open.surface) && elapsed >= 2000) {
                    b.show(open.id, &open.context);
                    self.retire(b, open.surface, true);
                    return;
                }
                // Wait for both native animation completion and a drawn frame.
                if elapsed >= 240 && b.drawn(open.surface) && b.completed(open.surface) {
                    open.submitted = true;
                    b.show(open.id, &open.context);
                }
            } else if b.front(open.id) {
                open.seen = true;
                if b.ready(open.id) {
                    open.ready = open.ready.saturating_add(1);
                    if open.ready >= 3 {
                        let start = *open.fade.get_or_insert_with(|| b.now());
                        let progress = b.now().wrapping_sub(start);
                        if progress >= 180 {
                            self.retire(b, open.surface, true);
                            return;
                        }
                        b.fade(open.surface, (255 - progress * 255 / 180) as u8);
                    }
                }
            } else if open.seen || !b.home() || elapsed >= 3000 {
                self.retire(b, open.surface, true);
                return;
            }
            self.opening = Some(open);
        } else if let Some((id, context, retries)) = self.pending.take() {
            if retries != 0 && b.screen_on() {
                if b.front(id) && b.ready(id) {
                    b.animate_root(id, &context);
                } else {
                    self.pending = Some((id, context, retries - 1));
                }
            }
        }
    }
}
