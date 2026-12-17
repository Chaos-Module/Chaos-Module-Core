// SPDX-License-Identifier: Apache-2.0
//! Legacy application preferences are lists of NUL-terminated package names.
//! Reject incomplete or corrupt records before updating either catalog.
use super::{
    catalog::{name, package_id, Book, Package, EXCLUDED, HIDDEN, LIMIT},
    Result, BAD,
};
pub(super) const SCOPE_LEN: usize = super::catalog::MAX_VIEW;
pub(super) const KEEP_LEN: usize = 4 + 44 * LIMIT;
pub(super) const EXCL_LEN: usize = KEEP_LEN + 4;
pub(super) fn deep(bytes: &[u8]) -> Result<bool> {
    match bytes {
        b"" | b"0" | b"20" => Ok(true),
        b"1" | b"21" => Ok(false),
        _ => Err(BAD),
    }
}
fn sum(data: &[u8]) -> [u8; 4] {
    data.iter().map(|b| *b as u32).sum::<u32>().to_le_bytes()
}
fn slots(data: &[u8], flag: u32, mut visit: impl FnMut(&Package) -> Result<()>) -> Result<()> {
    if data.is_empty() {
        return Ok(());
    }
    let body = match (data.get(..4), flag) {
        (Some(b"KH01"), HIDDEN) | (Some(b"EX01"), EXCLUDED) => &data[4..],
        (Some(b"EX02"), EXCLUDED) if data.len() >= 8 => {
            let (content, check) = data.split_at(data.len() - 4);
            if sum(&content[4..]) != check {
                return Err(BAD);
            }
            &content[4..]
        }
        _ => return Err(BAD),
    };
    if ![40 * 44, 64 * 44].contains(&body.len()) {
        return Err(BAD);
    }
    for (i, slot) in body.chunks_exact(44).enumerate() {
        let text = name(slot);
        if text.is_empty() {
            continue;
        }
        if !package_id(text) || body[..i * 44].chunks_exact(44).any(|p| name(p) == text) {
            return Err(BAD);
        }
        let mut pkg = [0; 44];
        pkg[..text.len()].copy_from_slice(text);
        visit(&pkg)?;
    }
    Ok(())
}
pub(super) fn apply(book: &mut Book, data: &[u8], flag: u32) -> Result<()> {
    slots(data, flag, |pkg| {
        if let Some(i) = book.find(pkg) {
            book.rows[i].entry.flags |= flag;
        }
        Ok(())
    })
}
pub(super) fn encode(
    book: &Book,
    data: &[u8],
    flag: u32,
    deep: bool,
    removed: &[Package],
    out: &mut [u8],
) -> Result<()> {
    let excl = flag == EXCLUDED;
    if out.len() != if excl { EXCL_LEN } else { KEEP_LEN } {
        return Err(-22);
    }
    out.fill(0);
    out[..4].copy_from_slice(if excl { b"EX02" } else { b"KH01" });
    let mut pos = 4;
    let mut push = |pkg: &Package| {
        if pos >= KEEP_LEN {
            return Err(-28);
        }
        out[pos..pos + 44].copy_from_slice(pkg);
        pos += 44;
        Ok(())
    };
    // Cleaning up an unrelated, temporarily unregistered package would lose
    // the user's preference. Only explicit removal may forget that identity.
    slots(data, flag, |pkg| {
        if book.find(pkg).is_none() && !removed.contains(pkg) {
            push(pkg)
        } else {
            Ok(())
        }
    })?;
    if excl || !deep {
        for row in book.entries() {
            if row.entry.flags & flag != 0 {
                push(&row.entry.package)?;
            }
        }
    }
    if excl {
        let checksum = sum(&out[4..KEEP_LEN]);
        out[KEEP_LEN..].copy_from_slice(&checksum);
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::super::catalog::EMPTY;
    use super::*;
    #[test]
    fn old_slots_upgrade_without_losing_absent_packages() {
        let mut b = Book::empty();
        b.read([
            br#"{"InstalledApps":[{"package":"org.one"},{"package":"org.two"}]}"#,
            EMPTY,
        ])
        .unwrap();
        for (flag, magic) in [(HIDDEN, b"KH01"), (EXCLUDED, b"EX01")] {
            let mut old = [0u8; 4 + 40 * 44];
            old[..4].copy_from_slice(magic);
            old[4..11].copy_from_slice(b"org.one");
            old[48..55].copy_from_slice(b"org.old");
            apply(&mut b, &old, flag).unwrap();
            assert_ne!(b.rows[0].entry.flags & flag, 0);
            b.rows[1].entry.flags |= flag;
            b.rows[0].entry.flags &= !flag;
            let mut new = vec![0; if flag == EXCLUDED { EXCL_LEN } else { KEEP_LEN }];
            encode(&b, &old, flag, false, &[], &mut new).unwrap();
            assert_eq!(&new[4..11], b"org.old");
            assert_eq!(&new[48..55], b"org.two");
            assert_eq!(apply(&mut b, &new, flag), Ok(()));
            if flag == EXCLUDED {
                let total = b"org.oldorg.two".iter().map(|b| *b as u32).sum::<u32>();
                assert_eq!(&new[KEEP_LEN..], &total.to_le_bytes());
                new[9] ^= 1;
                assert_eq!(apply(&mut b, &new, flag), Err(BAD));
            } else {
                encode(&b, &old, flag, true, &[], &mut new).unwrap();
                assert_eq!(new[48], 0);
            }
        }
        for (src, expected) in [
            (b"20".as_slice(), true),
            (b"21", false),
            (b"0", true),
            (b"1", false),
            (b"", true),
        ] {
            assert_eq!(deep(src), Ok(expected));
        }
        assert_eq!(deep(b"22"), Err(BAD));
    }
}
