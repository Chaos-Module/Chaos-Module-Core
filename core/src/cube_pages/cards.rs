// SPDX-License-Identifier: Apache-2.0
//! Size-gated Cube UI tail. All widgets and touch geometry live in chaos-ui.
use super::*;

#[repr(C)]
pub(super) struct Status {
    title: *const u8,
    subtitle: *const u8,
    left: *const u8,
    right: *const u8,
    open: u32,
    left_action: u32,
    right_action: u32,
    flags: u32,
}

unsafe fn reserve(owner: u32, n: usize) -> Result<&'static mut Render, i32> {
    if !cube_runtime::is_ui_owner() {
        return Err(-13);
    }
    let frame = (&mut *ptr::addr_of_mut!(RENDER))
        .as_mut()
        .filter(|f| f.owner == owner)
        .ok_or(-13)?;
    if frame.count + n > ROWS {
        return Err(-28);
    }
    #[cfg(chaos_target_generated)]
    if frame.window.is_some() || scrolling::refilling() {
        return Err(-22);
    }
    Ok(frame)
}

unsafe fn slots<const N: usize>(
    f: &Render,
    ids: [u32; N],
) -> [Option<unsafe extern "C" fn(*mut c_void)>; N] {
    core::array::from_fn(|i| (ids[i] != 0).then_some(CLICK[f.count + i]))
}
unsafe fn finish(f: &mut Render, ids: &[u32], height: i32) -> i32 {
    for &id in ids {
        ACTIONS[f.count] = (id != 0).then_some(id as u16);
        f.count += 1;
    }
    f.y += height;
    0
}

pub(super) unsafe extern "C" fn status_card(owner: u32, data: *const Status) -> i32 {
    if !cube_runtime::is_ui_owner() { return -13; }
    if data.is_null() || !data.is_aligned() {
        return -22;
    }
    let spec = &*data;
    let ids = [spec.open, spec.left_action, spec.right_action];
    if spec.flags > 7 || ids.iter().any(|id| *id > 65535) {
        return -22;
    }
    let (Some(title), Some(value), Some(left), Some(right)) = (
        text(spec.title, 128),
        text(spec.subtitle, 128),
        text(spec.left, 32),
        text(spec.right, 32),
    ) else {
        return -22;
    };
    #[cfg(chaos_target_generated)]
    if let Some(frame) = (&mut *ptr::addr_of_mut!(RENDER)).as_mut().filter(|f| f.owner == owner) {
        if let Some(window) = &mut frame.window {
            return window.status_card(frame.content, &mut frame.y, [title, value, left, right], spec.flags, ids);
        }
    }
    let frame = match reserve(owner, 3) {
        Ok(f) => f,
        Err(e) => return e,
    };
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    if let Some(h) = status_rows::defer(frame, spec.flags, [title, value, left, right]) {
        return finish(frame, &ids, h + 8);
    }
    let [open, a, b] = slots(frame, ids);
    let spec = chaos_ui::StatusCard {
        info: chaos_ui::InfoCardSpec {
            y: frame.y,
            title,
            value,
        },
        captions: [left, right],
        active: [spec.flags & 1 != 0, spec.flags & 2 != 0],
        selected: spec.flags & 4 != 0,
        open,
        actions: [a, b],
    };
    let Some((_surface, h)) = chaos_ui::status_card(&components::backend(), frame.content, spec) else {
        return -12;
    };
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    status_rows::mounted(frame.content, _surface);
    finish(frame, &ids, h + 8)
}
pub(super) unsafe extern "C" fn styled_pair(
    owner: u32,
    l: *const u8,
    a: u32,
    r: *const u8,
    b: u32,
    active: u32,
) -> i32 {
    // Refill retains the original batch controls and their action slots.
    #[cfg(chaos_target_generated)]
    if scrolling::refilling() && cube_runtime::is_ui_owner()
        && (&*ptr::addr_of!(RENDER)).as_ref().is_some_and(|f| f.owner == owner && f.window.is_none())
    { return 0; }
    let f = match reserve(owner, 2) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if a > 65535 || b > 65535 || active > 3 {
        return -22;
    }
    let (Some(l), Some(r)) = (text(l, 32), text(r, 32)) else {
        return -22;
    };
    let tones = [1, 2].map(|bit| {
        if active & bit == 0 {
            chaos_ui::ButtonKind::Secondary
        } else {
            chaos_ui::ButtonKind::Primary
        }
    });
    let pair = chaos_ui::styled_action_pair(
        &components::backend(),
        f.content,
        f.y,
        [l, r],
        tones,
        slots(f, [a, b]),
    );
    if pair.iter().any(|b| b.obj.is_null() || b.label.is_null()) {
        return -12;
    }
    finish(f, &[a, b], 80)
}
pub(super) unsafe extern "C" fn edition(owner: u32, product: *const u8, version: *const u8) -> i32 {
    let f = match reserve(owner, 1) {
        Ok(f) => f,
        Err(e) => return e,
    };
    let (Some(name), Some(ver)) = (text(product, 24), text(version, 16)) else {
        return -22;
    };
    let logo = crate::components::asset!("about_logo.bin")
        .as_ptr()
        .cast();
    if chaos_ui::edition_brand_card(
        &components::backend(),
        &components::image_backend(),
        f.content,
        f.y,
        logo,
        [b"Chaos\0", name, ver],
    )
    .is_none()
    {
        return -12;
    }
    finish(f, &[0], 229)
}

// This view owns no input or provider session. Only a live, matching page
// receives cancellation. In particular cancellation is not a write event.
static mut MASKED: Option<(u32, u32, u16)> = None;
pub(super) unsafe fn cancel_masked() {
    if let Some((owner, page, action)) = ptr::replace(ptr::addr_of_mut!(MASKED), None) {
        if let Some((pages, current)) = SELECTED.and_then(active_pages) {
            if owner == current && STACK[DEPTH] == page {
                (pages.event)(page, action as u32);
                DIRTY = true;
            }
        }
    }
}
pub(super) unsafe fn clear_masked() {
    MASKED = None;
}
pub(super) unsafe fn masked_edit(index: usize) -> bool {
    index < 11 && MASKED.is_some_and(|(_, page, _)| page == STACK[DEPTH])
}
pub(super) unsafe extern "C" fn masked_keypad(owner: u32, filled: u32, base: u32) -> i32 {
    let frame = match reserve(owner, 11) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if frame.count != 0
        || frame.keyboard
        || filled > 6
        || !(1..=65524).contains(&base)
        || matches!(INPUT_RETURN, Some(_))
    {
        return -22;
    }
    let callbacks = core::array::from_fn(|i| CLICK[i]);
    if !chaos_ui::masked_keypad(&components::backend(), SURFACE, filled as usize, callbacks) {
        return -12;
    }
    MASKED = Some((owner, STACK[DEPTH], (base + 11) as u16));
    for i in 0..11 {
        ACTIONS[i] = Some(base as u16 + i as u16);
    }
    frame.count = ROWS;
    frame.keyboard = true;
    0
}
