//! Theme removal uses the same page transition and single-use click permit as
//! file removal. The leading zero makes this key disjoint from any file path.
use super::*;
fn key(kind: u8, slot: u8, name: &[u8; 13]) -> [u8; 16] {
    let mut out = [0; 16];
    out[1] = kind;
    out[2] = slot;
    out[3..].copy_from_slice(name);
    out
}
pub(crate) unsafe fn theme_permit(owner: u32, kind: u8, slot: u8, name: &[u8; 13]) -> bool {
    ptr::replace(ptr::addr_of_mut!(DELETE_PERMIT), None).is_some_and(|p| {
        p.owner == owner && p.action == 30 && p.path[..p.length] == key(kind, slot, name)
    })
}
pub(crate) unsafe fn theme_prompt(owner: u32, kind: u8, slot: u8, name: &[u8; 13]) -> i32 {
    let Some(frame) = (&mut *ptr::addr_of_mut!(RENDER)).as_mut() else {
        return -13;
    };
    if frame.owner != owner || frame.count >= ROWS || matches!(CONFIRMATION, Some(_)) {
        return -22;
    }
    let mut value = Confirmation {
        owner,
        path: [0; DATA_RELATIVE_PATH_BYTES],
        length: 16,
        action: 30,
        button: frame.count,
    };
    value.path[..16].copy_from_slice(&key(kind, slot, name));
    let n = name.iter().position(|&b| b == 0).unwrap_or(12);
    let mut text = [0; 72];
    let mut at = 0;
    for s in [
        if kind == 1 {
            "是否删除字体：\n「"
        } else {
            "是否删除图标包：\n「"
        }
        .as_bytes(),
        &name[..n],
        "」？".as_bytes(),
    ] {
        text[at..at + s.len()].copy_from_slice(s);
        at += s.len();
    }
    CONFIRMATION = Some(value);
    chaos_ui::named_delete_confirmation(
        &components::backend(),
        &components::image_backend(),
        SURFACE,
        concat!(env!("CHAOS_ASSET_DIR"), "/delete_confirm.bin\0")
            .as_ptr()
            .cast(),
        concat!(env!("CHAOS_ASSET_DIR"), "/delete_symbol.bin\0")
            .as_ptr()
            .cast(),
        Some(CLICK[frame.count]),
        &text[..=at],
        if n > 9 && name.is_ascii() { 24 } else { 28 },
    );
    ACTIONS[frame.count] = Some(30);
    frame.count += 1;
    0
}
