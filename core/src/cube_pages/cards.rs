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
    let frame = match reserve(owner, 3) {
        Ok(f) => f,
        Err(e) => return e,
    };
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
    let Some((_, h)) = chaos_ui::status_card(&components::backend(), frame.content, spec) else {
        return -12;
    };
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
    let logo = concat!(env!("CHAOS_ASSET_DIR"), "/about_logo.bin\0")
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
