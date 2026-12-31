//! UI-thread motion ownership. Firmware calls occur after scheduler borrows end.
//! Every registration is removed before its containing object tree is deleted.

use crate::platform;
use chaos_ui::motion::{mix_color, Key, Mode, Owner, Preset, Tracks, ONE};
use core::{ffi::c_void, ptr};

const OBJECTS: usize = 256;
const TRACKS: usize = 48;
const COLOR: u8 = 0;

type DrawSwitch = unsafe fn(chaos_ui::SwitchVisual, i32);
type DrawRadio = unsafe fn(chaos_ui::RadioVisual, i32);

#[derive(Clone, Copy)]
enum Paint {
    Press,
    OverlayPress,
    KeyPress(*mut c_void),
    Switch(chaos_ui::SwitchVisual, DrawSwitch),
    Radio(chaos_ui::RadioVisual, DrawRadio),
    Value(unsafe fn(*mut c_void, i32)),
}

#[derive(Clone, Copy)]
struct Node {
    object: *mut c_void,
    parent: *mut c_void,
    parent_slot: u16,
    serial: u32,
    background: u32,
    value: i32,
    rest: i32,
    paint: Paint,
    has_background: bool,
    bound: bool,
}

impl Node {
    const EMPTY: Self = Self {
        object: ptr::null_mut(), parent: ptr::null_mut(), parent_slot: OBJECTS as u16, serial: 0,
        background: 0, value: 0, rest: 0, paint: Paint::Press,
        has_background: false, bound: false,
    };

    fn key(self) -> Key {
        Key { owner: Owner { page: self.parent as usize, generation: self.serial },
            object: self.object as usize, property: COLOR }
    }
}

// Keep slot numbers stable for parent links. Skip unused capacity on the hot
// paths (creation, pointer callbacks, frame rendering and page teardown).
static mut END: usize = 0;
static mut NODES: [Node; OBJECTS] = [Node::EMPTY; OBJECTS];
static mut ANIMATIONS: Tracks<TRACKS> = Tracks::new();
static mut TIMER: *mut c_void = ptr::null_mut();
static mut SERIAL: u32 = 0;
static mut LAST_MS: Option<u32> = None;
static mut MODE: Mode = Mode::Full;

#[cfg(feature = "cube-intake")]
struct Tap {
    key: Key,
    start: (i32, i32),
    cancelled: bool,
}

#[cfg(feature = "cube-intake")]
static mut TAP: Option<Tap> = None;

#[cfg(feature = "cube-intake")]
pub(crate) unsafe fn cancel_tap() {
    if let Some(tap) = (&mut *ptr::addr_of_mut!(TAP)).as_mut() { tap.cancelled = true; }
}

#[cfg(feature = "cube-intake")]
pub(crate) unsafe fn accepts_tap(event: *mut c_void) -> bool {
    let object = platform::motion_event_object(event);
    let Some(index) = find(object) else { return true; };
    let Some(tap) = (&*ptr::addr_of!(TAP)).as_ref().filter(|tap| tap.key == NODES[index].key()) else {
        return true;
    };
    if tap.cancelled { return false; }
    let Some((x, y)) = platform::touch_point(event) else { return true; };
    let dx = x - tap.start.0;
    let dy = (y - tap.start.1).abs();
    let moved = dx.abs().max(dy) >= 28;
    if moved {
        cancel_tap();
        // Some touch paths report a click when a drag ends on the row.
        // Route the missed horizontal gesture once, through the app owner.
        // A horizontal key drag belongs to the scrolling keyboard, including
        // at its end stops. Cancel the tap but never synthesize Back.
        if dx >= 48 && dx > dy * 2 && !matches!(NODES[index].paint, Paint::KeyPress(_)) {
            crate::navigation::defer_swipe();
        }
    }
    !moved
}

unsafe fn find(object: *mut c_void) -> Option<usize> {
    if object.is_null() { return None; }
    (0..END).find(|&index| NODES[index].object == object)
}

#[cfg(feature = "cube-intake")]
pub(crate) unsafe fn in_tree(mut object: *mut c_void, root: *mut c_void) -> bool {
    while let Some(index) = find(object) {
        if object == root { return true; }
        object = NODES[index].parent;
    }
    false
}

pub(crate) unsafe fn register(object: *mut c_void, parent: *mut c_void) {
    if object.is_null() || parent.is_null() { return; }
    let mut free = None;
    let mut parent_slot = OBJECTS as u16;
    for index in 0..END {
        let current = NODES[index].object;
        if current == object { return; }
        if current == parent { parent_slot = index as u16; }
        if current.is_null() && free.is_none() { free = Some(index); }
    }
    if let Some(index) = free.or_else(|| (END < OBJECTS).then_some(END)) {
        END = END.max(index + 1);
        SERIAL = SERIAL.wrapping_add(1);
        NODES[index] = Node { object, parent, parent_slot, serial: SERIAL, ..Node::EMPTY };
    }
}

pub(crate) unsafe fn background(object: *mut c_void, color: u32) {
    if let Some(index) = find(object) {
        NODES[index].background = color;
        NODES[index].has_background = true;
    }
}

/// Subscribe separately from the existing click callback, preserving native
/// click/scroll arbitration and the callback's original event and ABI.
pub(crate) unsafe fn bind_press(object: *mut c_void) {
    let Some(index) = find(object) else { return; };
    if NODES[index].bound || !NODES[index].has_background { return; }
    NODES[index].bound = true;
    for code in [1, 2, 3, 8] {
        platform::lv_obj_add_event_cb(object, feedback as *const () as *const c_void,
            code, ptr::null_mut());
    }
}

/// Header glyphs already live below an invisible hit target. Animate the
/// target's opacity without moving the glyph or changing its touch bounds.
pub(crate) unsafe fn bind_overlay_press(object: *mut c_void, parent: *mut c_void) {
    register(object, parent);
    let Some(index) = find(object) else { return; };
    if NODES[index].bound { return; }
    NODES[index].paint = Paint::OverlayPress;
    background(object, 0xffffff);
    platform::lv_obj_set_style_bg_color(object, 0xffffff, 0);
    bind_press(object);
}

pub(crate) unsafe fn bind_key_press(key: *mut c_void, fill: *mut c_void) {
    let Some(index) = find(key) else { return; };
    if fill.is_null() {
        bind_overlay_press(key, NODES[index].parent);
    } else {
        NODES[index].paint = Paint::KeyPress(fill);
    }
}

unsafe extern "C" fn feedback(event: *mut c_void) {
    if event.is_null() { return; }
    let object = platform::motion_event_object(event);
    let Some(index) = find(object) else { return; };
    let code = platform::lv_event_get_code(event);
    #[cfg(feature = "cube-intake")]
    if code != 1 { crate::navigation::pointer_event(event); }
    let pressed = match code { 1 => true, 3 | 8 => false, _ => return };
    let mut node = NODES[index];
    #[cfg(feature = "cube-intake")]
    if pressed {
        TAP = platform::touch_point(event).map(|start| Tap { key: node.key(), start, cancelled: false });
        crate::navigation::pointer_event(event);
    }
    let key = matches!(node.paint, Paint::KeyPress(_));
    if key && pressed && node.value < ONE / 2 {
        (*ptr::addr_of_mut!(ANIMATIONS)).cancel_object(object as usize);
        apply(node.key(), ONE / 2);
        node = NODES[index];
    }
    let target = if pressed { ONE } else { 0 };
    let preset = if pressed || key { Preset::Press } else { Preset::Release };
    animate(node, target, preset);
}

/// Apply the caller's logical state immediately and animate the retained visual.
/// The track and its knob share both their animation and their lifetime.
pub(crate) unsafe fn switch_to(switch: &mut chaos_ui::Switch, on: bool, draw: DrawSwitch) {
    if switch.on == on { return; }
    let previous = if switch.on { ONE } else { 0 };
    let target = if on { ONE } else { 0 };
    switch.on = on;
    let visual = switch.visual();
    let Some(index) = find(switch.track) else {
        draw(visual, target);
        return;
    };
    let node = &mut NODES[index];
    if !matches!(node.paint, Paint::Switch(..)) {
        node.value = previous;
    }
    node.paint = Paint::Switch(visual, draw);
    node.rest = target;
    let node = *node;
    animate(node, target, Preset::Selection);
}

pub(crate) unsafe fn switch_position(track: *mut c_void, on: bool) -> i32 {
    find(track).filter(|&index| matches!(NODES[index].paint, Paint::Switch(..)))
        .map_or(if on { ONE } else { 0 }, |index| NODES[index].value)
}

/// A Cube redraw may replace its widgets. Carry the last visible knob
/// position onto the replacement while the module's new state stays final.
pub(crate) unsafe fn switch_from(switch: &chaos_ui::Switch, position: i32, draw: DrawSwitch) {
    let target = if switch.on { ONE } else { 0 };
    if position == target || MODE == Mode::Reduced { return; }
    let Some(index) = find(switch.track) else { return; };
    NODES[index].paint = Paint::Switch(switch.visual(), draw);
    NODES[index].rest = target;
    let node = NODES[index];
    apply(node.key(), position);
    animate(NODES[index], target, Preset::Selection);
}

pub(crate) unsafe fn radio_to(radio: chaos_ui::RadioVisual, selected: bool, draw: DrawRadio) {
    let target = if selected { ONE } else { 0 };
    let Some(index) = find(radio.ring) else {
        draw(radio, target);
        return;
    };
    let node = &mut NODES[index];
    if matches!(node.paint, Paint::Radio(..)) && node.rest == target {
        return;
    }
    node.paint = Paint::Radio(radio, draw);
    node.rest = target;
    // On selection start with a compact, already visible mark. Hide the
    // old mark immediately so rapid changes always show exactly one choice.
    node.value = if selected && MODE == Mode::Full { ONE / 4 } else { target };
    let node = *node;
    (*ptr::addr_of_mut!(ANIMATIONS)).cancel_object(node.object as usize);
    apply(node.key(), node.value);
    if node.value == target {
        stop_if_idle();
    } else {
        animate(node, target, Preset::SelectionMark);
    }
}

unsafe fn animate(node: Node, target: i32, preset: Preset) {
    let animations = &mut *ptr::addr_of_mut!(ANIMATIONS);
    if !animations.animate(node.key(), node.value, target, preset, MODE) {
        apply(node.key(), target);
        return;
    }
    if MODE == Mode::Reduced {
        advance(4_000);
        return;
    }
    if TIMER.is_null() {
        LAST_MS = platform::motion_milliseconds();
        TIMER = platform::lv_timer_create(tick, 16, ptr::null_mut());
        if TIMER.is_null() { advance(4_000); }
    }
}

/// Drive one retained property on a registered object. Its owner supplies the
/// draw callback and the visible initial value when the property is attached.
pub(crate) unsafe fn value_to(
    object: *mut c_void,
    initial: i32,
    target: i32,
    preset: Preset,
    draw: unsafe fn(*mut c_void, i32),
) {
    let Some(index) = find(object) else {
        if !object.is_null() { draw(object, target); }
        return;
    };
    let node = &mut NODES[index];
    let attached = matches!(node.paint, Paint::Value(_));
    if attached {
        if node.rest == target { return; }
    } else {
        node.value = initial;
    }
    node.paint = Paint::Value(draw);
    node.rest = target;
    let node = *node;
    if attached || node.value != target {
        animate(node, target, preset);
    } else {
        apply(node.key(), target);
    }
}

pub(crate) unsafe fn enter(
    object: *mut c_void,
    initial: i32,
    preset: Preset,
    draw: unsafe fn(*mut c_void, i32),
) -> bool {
    let Some(index) = find(object) else { return false; };
    (*ptr::addr_of_mut!(ANIMATIONS)).cancel_object(object as usize);
    let node = &mut NODES[index];
    node.paint = Paint::Value(draw);
    node.value = if MODE == Mode::Full { initial } else { 0 };
    node.rest = 0;
    let node = *node;
    apply(node.key(), node.value);
    if node.value != 0 {
        animate(node, 0, preset);
    }
    true
}

unsafe fn apply(key: Key, value: i32) {
    let object = key.object as *mut c_void;
    let Some(index) = find(object) else { return; };
    let node = NODES[index];
    if node.serial != key.owner.generation { return; }
    NODES[index].value = value;
    match node.paint {
        Paint::Switch(visual, draw) => return draw(visual, value),
        Paint::Radio(visual, draw) => return draw(visual, value),
        Paint::Value(draw) => return draw(object, value),
        Paint::KeyPress(fill) => {
            let color = mix_color(chaos_ui::THEME.surface, 0x505050, value);
            return platform::lv_obj_set_style_bg_color(fill, color, 0);
        }
        Paint::OverlayPress => {
            let opacity = (34 * value.clamp(0, ONE) + ONE / 2) / ONE;
            return platform::lv_obj_set_style_bg_opa(object, opacity as u8, 0);
        }
        Paint::Press => {}
    }
    // A local surface lift keeps text and touch geometry stable. Other motion
    // properties are added through the shared library and target adapter.
    let mut highlight = 0;
    for shift in [0, 8, 16] {
        highlight |= (((node.background >> shift) & 255) + 24).min(255) << shift;
    }
    platform::lv_obj_set_style_bg_color(object, mix_color(node.background, highlight, value), 0);
}

unsafe fn advance(elapsed: u32) {
    let mut frames = [None; TRACKS];
    (*ptr::addr_of_mut!(ANIMATIONS)).advance(elapsed, &mut frames);
    for frame in frames.into_iter().flatten() { apply(frame.key, frame.value); }
    stop_if_idle();
}

unsafe fn stop_if_idle() {
    if !(*ptr::addr_of!(ANIMATIONS)).pending() && !TIMER.is_null() {
        let timer = TIMER;
        TIMER = ptr::null_mut();
        platform::lv_timer_del(timer);
    }
}

unsafe extern "C" fn tick(timer: *mut c_void) {
    if timer.is_null() || timer != TIMER { return; }
    let now = platform::motion_milliseconds();
    let elapsed = match (now, LAST_MS) {
        (Some(now), Some(previous)) => now.wrapping_sub(previous),
        _ => 16,
    };
    LAST_MS = now;
    advance(elapsed);
}

unsafe fn tree_members(root: *mut c_void) -> [bool; OBJECTS] {
    let mut members = [false; OBJECTS];
    if root.is_null() { return members; }
    for index in 0..END {
        members[index] = NODES[index].object == root || NODES[index].parent == root;
    }
    for _ in 0..END {
        let mut changed = false;
        for index in 0..END {
            if members[index] || NODES[index].object.is_null() { continue; }
            // Slots can be reused in any order. Check identity and iterate to
            // a fixed point, without a fresh table scan for every child.
            let parent = NODES[index].parent_slot as usize;
            if parent < END && members[parent] && NODES[parent].object == NODES[index].parent {
                members[index] = true;
                changed = true;
            }
        }
        if !changed { break; }
    }
    members
}

/// Snapshot descendants first so removing a parent never hides its children.
pub(crate) unsafe fn forget_tree(root: *mut c_void) {
    let pending = (*ptr::addr_of!(ANIMATIONS)).pending();
    for (index, member) in tree_members(root).into_iter().take(END).enumerate() {
        if member {
            if pending {
                (*ptr::addr_of_mut!(ANIMATIONS)).cancel_object(NODES[index].object as usize);
            }
            #[cfg(feature = "cube-intake")]
            crate::scroll_indicator::forget_object(NODES[index].object);
            NODES[index] = Node::EMPTY;
        }
    }
    while END != 0 && NODES[END - 1].object.is_null() { END -= 1; }
    stop_if_idle();
}

pub(crate) unsafe fn settle_tree(root: *mut c_void) {
    let pending = (*ptr::addr_of!(ANIMATIONS)).pending();
    for (index, member) in tree_members(root).into_iter().take(END).enumerate() {
        if !member { continue; }
        let node = NODES[index];
        if pending {
            (*ptr::addr_of_mut!(ANIMATIONS)).cancel_object(node.object as usize);
        }
        if node.value != node.rest { apply(node.key(), node.rest); }
    }
    stop_if_idle();
}

/// Finish visible feedback before suspension. The owner calls this on pause.
pub(crate) unsafe fn settle() {
    // All owners are stopping. Clear the track table once instead of
    // scanning it once for each mounted object, including idle controls.
    ANIMATIONS = Tracks::new();
    for index in 0..END {
        let node = NODES[index];
        if node.value != node.rest { apply(node.key(), node.rest); }
    }
    stop_if_idle();
}

pub unsafe fn set_reduced_motion(reduced: bool) {
    MODE = if reduced { Mode::Reduced } else { Mode::Full };
    if reduced { settle(); }
}

pub(crate) unsafe fn reduced_motion() -> bool {
    MODE == Mode::Reduced
}
