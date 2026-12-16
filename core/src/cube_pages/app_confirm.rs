// SPDX-License-Identifier: Apache-2.0
//! Only the shared destructive-action screen can issue a one-shot permit.
//! Its key is disjoint from paths and theme entries, and includes both the
//! exact revision and the confirmed 64-bit set of application indices.
use super::*;

fn key(revision: &[u8; 32], bits: u64) -> [u8; 44] {
    let mut out = [0; 44];
    out[1..4].copy_from_slice(b"APP");
    out[4..36].copy_from_slice(revision);
    out[36..].copy_from_slice(&bits.to_le_bytes());
    out
}
pub(crate) unsafe fn app_permit(owner: u32, revision: &[u8; 32], bits: u64) -> bool {
    ptr::replace(ptr::addr_of_mut!(DELETE_PERMIT), None).is_some_and(|p| {
        p.owner == owner && p.action == 30 && p.path[..p.length] == key(revision, bits)
    })
}
pub(crate) unsafe fn app_prompt(owner: u32, revision: &[u8; 32], bits: u64, name: &[u8]) -> i32 {
    let Some(frame) = (&mut *ptr::addr_of_mut!(RENDER)).as_mut() else {
        return -13;
    };
    if frame.owner != owner
        || frame.count != 0
        || matches!(CONFIRMATION, Some(_))
        || bits == 0
        || name.len() > 63
        || name.contains(&0)
    {
        return -22;
    }
    let mut permit = Confirmation {
        owner,
        path: [0; DATA_RELATIVE_PATH_BYTES],
        length: 44,
        action: 30,
        button: frame.count,
    };
    permit.path[..44].copy_from_slice(&key(revision, bits));
    let total = bits.count_ones();
    let mut text = [0; 112];
    let mut pos = 0;
    let mut append = |bytes: &[u8]| {
        text[pos..pos + bytes.len()].copy_from_slice(bytes);
        pos += bytes.len();
    };
    if total == 1 {
        append("确定卸载应用\n「".as_bytes());
        append(name);
        append("」吗？".as_bytes());
    } else {
        append("确定卸载选中的\n".as_bytes());
        if total >= 10 {
            append(&[b'0' + (total / 10) as u8]);
        }
        append(&[b'0' + (total % 10) as u8]);
        append(" 个应用吗？".as_bytes());
    }
    CONFIRMATION = Some(permit);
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
        &text[..=pos],
        if total == 1 && name.len() > 15 {
            24
        } else {
            28
        },
    );
    ACTIONS[frame.count] = Some(30);
    frame.count += 1;
    0
}
