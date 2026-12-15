use super::{valid, word, S};

pub(super) unsafe fn original(id: u32) -> Option<u32> {
    // App records gained one word before the icon and ID on v4. Keep
    // traversal bounded even if a list is being rebuilt.
    let icon = if cfg!(chaos_p67_v4) { 16 } else { 12 };
    let head = word(S.theme_registry as u32, 0);
    if !valid(head, 8) {
        return None;
    }
    let mut p = word(head, 4);
    for _ in 0..256 {
        if !valid(p, (icon + 8) as usize) || p == head {
            break;
        }
        if word(p, icon + 4) & 65535 == id {
            return Some(word(p, icon));
        }
        p = word(p, 4)
    }
    None
}
