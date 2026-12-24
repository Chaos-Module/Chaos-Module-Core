//! Subordinate P67 surfaces. Match the public behavior of the original
//! Chaos background_surfaces and notification_icon. Never edit a file or
//! share a firmware bitmap for writing. All updates run on the UI owner.
use super::{home, platform, ptr, Obj, DELETE};
const LIMIT: usize = 128;
const BG: u32 = 29;
#[derive(Clone, Copy)]
struct Item {
    node: u32,
    region: usize,
    original: u32,
    applied: u32,
    image: bool,
    seen: bool,
}
const EMPTY: Item = Item {
    node: 0,
    region: 0,
    original: 0,
    applied: 0,
    image: false,
    seen: false,
};
static mut ITEMS: [Item; LIMIT] = [EMPTY; LIMIT];
static mut RESCAN: Option<u32> = None;
static mut LAST: [u32; 5] = [0; 5];
unsafe extern "C" fn gone(event: Obj) {
    if event.is_null() || *event.cast::<u32>() != *event.cast::<u32>().add(1) {
        return;
    }
    let id = platform::motion_event_object(event) as u32;
    for it in &mut *ptr::addr_of_mut!(ITEMS) {
        if it.node == id {
            *it = EMPTY;
        }
    }
}
unsafe fn release(i: usize) {
    let item = ITEMS[i];
    ITEMS[i] = EMPTY;
    if item.node == 0 {
        return;
    }
    home::unlisten(item.node, gone);
    if item.image {
        if home::notice_source(item.node) == Some(item.applied) {
            platform::lv_image_set_src(item.node as Obj, home::NOTICE_PATH.as_ptr().cast());
        }
    } else if home::style(item.node, BG) == item.applied {
        home::set(item.node, BG, item.original);
    }
}
pub(super) unsafe fn reset() {
    for i in 0..LIMIT {
        release(i);
    }
    LAST = [0; 5];
    RESCAN = None;
}
struct Scan {
    region: usize,
    root: u32,
    transparent: bool,
    remaining: usize,
    dirty: u32,
    empty: Option<u32>,
}
impl Scan {
    unsafe fn visit(&mut self, parent: u32, depth: u32) {
        if depth == 0 {
            return;
        }
        for i in 0..home::count(parent) {
            if self.remaining == 0 {
                return;
            }
            self.remaining -= 1;
            let node = home::child(parent, i);
            if node == 0 {
                continue;
            }
            let direct = parent == self.root;
            // Only change known native container classes. Preserve icon and
            // label styling, especially the active tint of control buttons.
            if self.region >= 3 && home::notice_source(node).is_some() {
                let current = home::notice_source(node).unwrap_or(0);
                if home::is_notice_path(current) {
                    let image = *self.empty.get_or_insert_with(|| home::notification_image());
                    if image != 0 {
                        self.apply(node, current, image, true);
                    }
                } else if current != 0 {
                    for j in 0..LIMIT {
                        if ITEMS[j].node == node && ITEMS[j].applied == current {
                            ITEMS[j].seen = true;
                            break;
                        }
                    }
                }
            } else if self.region >= 3 && home::notice_container(node) {
                // Clear only the scroller. Keep the native message cards,
                // labels, icons and hit targets in their original order.
                self.apply(node, home::style(node, BG), 0, false);
            } else if home::object(node) {
                #[cfg(chaos_p65)]
                if self.region == 1 && direct && !self.transparent {
                    if let Some(dot) = home::watch_art::separator(self.root, node) {
                        self.apply(dot, home::style(dot, BG), 0, false);
                    }
                }
                let footer = self.region == 1
                    && direct
                    && home::count(node) == 1
                    && home::button(home::child(node, 0));
                #[cfg(chaos_p65)]
                if footer && self.transparent {
                    // Clear panels do not request a glass texture. Tint the
                    // stock Edit/Done button once, leaving its text intact.
                    let button = home::child(node, 0);
                    if let Some(cfg) = super::SETTINGS.filter(|c| c.flags & 16 == 0) {
                        let old = home::style(button, BG);
                        self.apply(button, old, (old.min(255) * cfg.alpha + 50) / 100, false);
                    }
                }
                if self.transparent || self.region >= 2 || footer {
                    let old = home::style(node, BG);
                    let target = if direct && self.region >= 2 { 150 } else { 0 };
                    self.apply(node, old, target, false);
                }
            }
            #[cfg(not(chaos_p67_v4))]
            if self.region == 2
                && direct
                && home::widget_list(node)
                && super::SETTINGS.is_some_and(|c| c.period != 0 && c.uses_frame())
            {
                self.apply(node, home::style(node, BG), 0, false);
            }
            if self.region >= 2 || self.transparent {
                self.visit(node, depth - 1);
            }
        }
    }
    unsafe fn apply(&mut self, node: u32, old: u32, value: u32, image: bool) {
        let mut free = None;
        for i in 0..LIMIT {
            let item = ITEMS[i];
            if item.node == node {
                ITEMS[i].seen = true;
                // Recycled notification rows can reinstall their stock
                // opacity. Never overwrite an unrelated third-party style.
                if self.region >= 3 && self.region == item.region && !image && !item.image
                    && old == item.original && value == item.applied && old != value
                {
                    home::set(node, BG, value);
                    self.dirty |= 1 << self.region;
                }
                return;
            }
            if item.node == 0 && free.is_none() {
                free = Some(i)
            }
        }
        if old == value || (!image && old < value) {
            return;
        }
        let Some(i) = free else { return };
        if !home::listen(node, gone, DELETE) {
            return;
        }
        ITEMS[i] = Item {
            node,
            region: self.region,
            original: old,
            applied: value,
            image,
            seen: true,
        };
        if image {
            platform::lv_image_set_src(node as Obj, value as _);
        } else {
            home::set(node, BG, value);
        }
        self.dirty |= 1 << self.region;
    }
}
pub(super) unsafe fn update(now: u32, roots: [u32; 5], transparent: bool) -> u32 {
    if LAST == roots && RESCAN.is_some_and(|t| now.wrapping_sub(t) < 450) {
        return 0;
    }
    RESCAN = Some(now);
    LAST = roots;
    for item in &mut *ptr::addr_of_mut!(ITEMS) {
        item.seen = false
    }
    let mut scan = Scan {
        region: 0,
        root: 0,
        remaining: 0,
        transparent,
        dirty: 0,
        empty: None,
    };
    for (index, &p) in roots.iter().enumerate() {
        if p == 0 || (!transparent && index == 0) {
            continue;
        }
        scan.region = index;
        scan.root = p;
        scan.remaining = 384;
        scan.visit(p, 8);
    }
    for i in 0..LIMIT {
        if ITEMS[i].node != 0 && !ITEMS[i].seen {
            scan.dirty |= 1 << ITEMS[i].region;
            release(i);
        }
    }
    scan.dirty
}
