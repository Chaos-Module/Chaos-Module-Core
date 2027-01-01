// SPDX-License-Identifier: Apache-2.0
//! A revision binds bit positions to exactly one on-disk catalog, including
//! exclusion flags. Never use the caller's copy of a package for system calls.
use super::{
    catalog::{name, Book, Package, Row, EMPTY, EXCLUDED, HIDDEN, MAX_JSON},
    journal::{self, Bytes, COUNT},
    prefs, Result, BAD, STALE,
};
use core::mem::{align_of, size_of};

// Keep variable shifts on native words. Core links a freestanding ARM
// object without the compiler runtime's 64-bit shift helpers.
#[inline(never)] // Inlining into mask loops can reintroduce __aeabi_llsl.
pub(super) fn bit(i: usize) -> u64 {
    let half = 1u32 << (i % 32);
    if i < 32 {
        u64::from(half)
    } else {
        u64::from(half) << 32
    }
}
pub(super) const INVALID_PREFERENCES: u32 = 512;
pub(super) struct Snapshot {
    pub issues: u32,
    raw: [Bytes; COUNT],
    storage: Bytes,
    pub deep: bool,
    pub revision: [u8; 32],
}
const _: () = assert!(size_of::<Book>() < MAX_JSON && align_of::<Book>() <= 8);
fn sources(raw: &[Bytes; COUNT]) -> [&[u8]; 2] {
    [&raw[0], if raw[1].is_empty() { EMPTY } else { &raw[1] }]
}
// AP01 records remain readable. AP02 can carry a bounded, independently
// authenticated installation receipt. Manual edits preserve opaque receipts
// without ever needing a key, a live provider or a registered application.
type Capture<'a> = dyn FnMut(&Row) -> Result<Option<Bytes>> + 'a;
fn read_scope(book: &mut Book, data: &[u8]) -> Result<()> {
    if data.is_empty() {
        return Ok(());
    }
    if !(36..=prefs::SCOPE_LEN).contains(&data.len()) {
        return Err(BAD);
    }
    let (body, hash) = data.split_at(data.len() - 32);
    let width = match &body[..4] {
        b"AP01" => 45,
        b"AP02" => 47,
        _ => return Err(BAD),
    };
    if super::digest(body) != hash {
        return Err(BAD);
    }
    // Validate the complete file before changing even a read-only listing.
    for apply in [false, true] {
        let mut last = [0u8; 44];
        let mut at = 4;
        let mut count = 0;
        while at < body.len() {
            let item = body.get(at..at + width).ok_or(BAD)?;
            let key: &Package = item[..44].try_into().unwrap();
            let len = name(key).len();
            count += 1;
            if count > super::catalog::LIMIT
                || !super::catalog::package_id(name(key))
                || key[len..].iter().any(|&v| v != 0)
                || key <= &last
                || item[44] > 1
            {
                return Err(BAD);
            }
            last = *key;
            let n = if width == 47 {
                u16::from_le_bytes([item[45], item[46]]) as usize
            } else {
                0
            };
            at += width;
            if n > body.len() - at {
                return Err(BAD);
            }
            if apply {
                if let Some(i) = book.find(key) {
                    let r = &mut book.rows[i];
                    if !r.entry.locked() {
                        r.scoped = true;
                        r.receipt = (at, n);
                        if item[44] == 1 {
                            r.entry.flags |= HIDDEN;
                        } else if r.source == 1 {
                            r.entry.flags &= !HIDDEN;
                        }
                    }
                }
            }
            at += n;
        }
    }
    Ok(())
}

fn receipt<'a>(old: &'a [u8], r: &Row) -> &'a [u8] {
    let (at, n) = r.receipt;
    old.get(at..at + n).unwrap_or_default()
}

#[inline(never)]
fn encode_scope(book: &Book, old: &[u8], capture: &mut Capture<'_>) -> Result<Bytes> {
    let mut order = [0u8; super::catalog::LIMIT];
    let mut count = 0;
    for (i, row) in book.entries().iter().enumerate() {
        if row.scoped && !row.entry.locked() {
            order[count] = i as u8;
            count += 1;
        }
    }
    // Bound both stack and code size on the UI thread.
    for i in 1..count {
        let mut j = i;
        while j != 0
            && book.rows[order[j - 1] as usize].entry.package
                > book.rows[order[j] as usize].entry.package
        {
            order.swap(j - 1, j);
            j -= 1;
        }
    }
    let mut additions: [Option<Bytes>; super::catalog::LIMIT] =
        [const { None }; super::catalog::LIMIT];
    let mut n = 4 + count * 47;
    for (slot, &index) in additions.iter_mut().zip(&order[..count]) {
        let row = &book.rows[index as usize];
        if row.source == 0 || row.receipt.1 == 0 {
            *slot = capture(row)?;
        }
        let len = slot.as_ref().map_or(row.receipt.1, |b| b.len());
        if len > u16::MAX as usize || n + len + 32 > prefs::SCOPE_LEN {
            return Err(-27);
        }
        n += len;
    }
    let mut out = Bytes::zeroed(n + 32)?;
    out[..4].copy_from_slice(b"AP02");
    let mut at = 4;
    for (slot, &index) in additions.iter().zip(&order[..count]) {
        let r = &book.rows[index as usize];
        let saved = slot.as_deref().unwrap_or_else(|| receipt(old, r));
        out[at..at + 44].copy_from_slice(&r.entry.package);
        out[at + 44] = u8::from(r.entry.hidden());
        out[at + 45..at + 47].copy_from_slice(&(saved.len() as u16).to_le_bytes());
        at += 47;
        out[at..at + saved.len()].copy_from_slice(saved);
        at += saved.len();
    }
    if at != n {
        return Err(BAD);
    }
    let digest = super::digest(&out[..n]);
    out[n..].copy_from_slice(&digest);
    Ok(out)
}

impl Snapshot {
    pub fn load() -> Result<Self> {
        Self::parse(journal::snapshot()?, false, 0)
    }
    // P67 serializes its entire live PM vector when another app is removed
    // or installed. A temporarily registered app can then appear twice. Only
    // the approved owner can attest that both entries still describe the same
    // installation. All ordinary listings and writes remain strict.
    pub fn load_verified(mut attest: impl FnMut(&Row, &[u8]) -> Result<()>) -> Result<Self> {
        let mut s = Self::parse(journal::snapshot()?, true, 0)?;
        if s.issues == 0 {
            return Ok(s);
        }
        if s.issues != super::catalog::DUPLICATE || !s.raw[5].starts_with(b"AP02") {
            return Err(BAD);
        }
        // Read the two sources independently. A duplicate within either file
        // is never a PM republication. Never publish a partial repair.
        let src = sources(&s.raw);
        let mut storage = Bytes::zeroed(size_of::<Book>())?;
        let hidden = unsafe { &mut *storage.as_mut_ptr().cast::<Book>() };
        hidden.read([EMPTY, src[1]])?;
        let active = unsafe { &mut *s.storage.as_mut_ptr().cast::<Book>() };
        active.read([src[0], EMPTY])?;
        read_scope(active, &s.raw[5])?;
        let mut count = 0;
        for row in &mut active.rows[..active.count] {
            let Some(i) = hidden.find(&row.entry.package) else {
                // This pass removes copies only. The normal reconciliation
                // pass handles all unrelated manual and provider selections.
                row.scoped = false;
                continue;
            };
            let proof = receipt(&s.raw[5], row);
            if !row.scoped || proof.is_empty() || !row.mirrors(&hidden.rows[i], src)? {
                return Err(BAD);
            }
            attest(row, proof)?;
            count += 1;
        }
        if count == 0 {
            return Err(BAD);
        }
        s.deep = false;
        let mut plan = [const { None }; COUNT];
        plan[0] = Some(s.encode(0)?);
        journal::commit(&s.raw, &plan)?;
        drop(s);
        Self::load()
    }
    // Only the idle owner may repair framing. Never infer missing rows or
    // rewrite unknown fields. Validate both lists and preferences together.
    pub fn repair_framing() -> Result<Self> {
        let original = journal::snapshot()?;
        let mut cleaned = [const { None }; COUNT];
        let mut changed = false;
        for i in 0..2 {
            let raw = &original[i][..];
            let mut body = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw);
            while matches!(body.last(), Some(0 | b' ' | b'\r' | b'\n' | b'\t')) {
                body = &body[..body.len() - 1];
            }
            if body.len() == raw.len() { continue; }
            if body.is_empty() { return Err(BAD); }
            let mut clean = Bytes::zeroed(body.len())?;
            clean.copy_from_slice(body);
            cleaned[i] = Some(clean);
            changed = true;
        }
        if !changed { return Self::load(); }
        let candidate = core::array::from_fn(|i| {
            cleaned[i].take().unwrap_or_else(|| {
                let raw = &original[i];
                let mut copy = Bytes::zeroed(raw.len()).expect("catalog buffer");
                copy.copy_from_slice(raw);
                copy
            })
        });
        Self::parse(candidate, false, 0)?;
        let plan = core::array::from_fn(|i| {
            if i >= 2 || !changed { return None; }
            let raw = &original[i];
            let mut body = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw);
            while matches!(body.last(), Some(0 | b' ' | b'\r' | b'\n' | b'\t')) { body = &body[..body.len()-1]; }
            let mut copy = Bytes::zeroed(body.len()).expect("catalog buffer");
            copy.copy_from_slice(body);
            Some(copy)
        });
        journal::commit(&original, &plan)?;
        Self::load()
    }
    pub fn listing() -> Result<Self> {
        let (files, invalid) = journal::listing()?;
        Self::parse(files, true, invalid)
    }
    fn parse(raw: [Bytes; COUNT], inspect: bool, mut issues: u32) -> Result<Self> {
        let revision = journal::revision(&raw);
        let deep = match prefs::deep(&raw[4]) {
            Err(BAD) if inspect => {
                issues |= INVALID_PREFERENCES;
                false
            }
            result => result?,
        };
        // Buffer is eight-byte aligned. Book is a plain, zero-valid collection
        // of integer arrays and bools. Its lifetime is bounded by this snapshot.
        let mut storage = Bytes::zeroed(size_of::<Book>())?;
        let book = unsafe { &mut *storage.as_mut_ptr().cast::<Book>() };
        if inspect {
            issues |= book.inspect(sources(&raw))?;
        } else {
            book.read(sources(&raw))?;
        }
        if let Err(e) = read_scope(book, &raw[5]) {
            if !inspect || e != BAD {
                return Err(e);
            }
            issues |= INVALID_PREFERENCES;
        }
        for (index, flag) in [(2, HIDDEN), (3, EXCLUDED)] {
            if let Err(e) = prefs::apply(book, &raw[index], flag) {
                if !inspect || e != BAD {
                    return Err(e);
                }
                // Never present a partially decoded preference file as valid.
                issues |= INVALID_PREFERENCES;
                for r in &mut book.rows[..book.count] {
                    if flag == EXCLUDED || r.source == 0 {
                        r.entry.flags &= !flag;
                    }
                }
            }
        }
        Ok(Self {
            issues,
            raw,
            storage,
            deep,
            revision,
        })
    }
    pub fn receipt(&self, row: &Row) -> &[u8] {
        receipt(&self.raw[5], row)
    }
    // A display preview needs only the parsed rows. Release both source
    // catalogs, preferences and receipts before retaining it between frames.
    pub(super) fn display_only(mut self) -> Result<Self> {
        for file in &mut self.raw {
            *file = Bytes::zeroed(0)?;
        }
        Ok(self)
    }
    pub fn book(&self) -> &Book {
        unsafe { &*self.storage.as_ptr().cast() }
    }
    pub fn book_mut(&mut self) -> &mut Book {
        unsafe { &mut *self.storage.as_mut_ptr().cast() }
    }
    pub fn one(&self, selected: u64) -> Result<&Row> {
        if !selected.is_power_of_two() {
            return Err(-22);
        }
        self.book()
            .entries()
            .get(selected.trailing_zeros() as usize)
            .ok_or(-22)
    }
    pub fn validate(&self, revision: &[u8; 32], bits: u64, edit: bool) -> Result<()> {
        if &self.revision != revision {
            return Err(STALE);
        }
        if bits == 0 || (64 - bits.leading_zeros()) as usize > self.book().count {
            return Err(-22);
        }
        if edit {
            for (i, row) in self.book().entries().iter().enumerate() {
                if bits & bit(i) != 0
                    && (row.entry.locked()
                        || bits.count_ones() > 1 && row.entry.flags & EXCLUDED != 0)
                {
                    return Err(-13);
                }
            }
        }
        Ok(())
    }
    /// This also covers a restart during an asynchronous uninstall. Its
    /// temporary active record still has a KH01 entry until verified absent.
    pub fn needs_migration(&self) -> bool {
        self.book()
            .entries()
            .iter()
            .any(|r| r.source != r.destination(self.deep))
    }
    pub fn watch_hidden(&self) -> bool {
        self.book()
            .entries()
            .iter()
            .any(|r| r.entry.hidden() && !r.entry.locked())
            || self.raw[2].get(4..).is_some_and(|payload| {
                payload.chunks_exact(44).any(|p| {
                    p[0] != 0
                        && !self
                            .book()
                            .entries()
                            .iter()
                            .any(|row| name(&row.entry.package) == name(p))
                })
            })
    }
    fn writable(&self) -> Result<()> {
        if self.issues == 0 {
            Ok(())
        } else {
            Err(-30)
        }
    }
    pub fn check(&self) -> Result<()> {
        self.writable()?;
        journal::check(&self.raw)
    }
    fn encode(&self, target: usize) -> Result<Bytes> {
        let mut length = 0usize;
        let mut fill = |s: &[u8]| {
            length = length
                .checked_add(s.len())
                .filter(|n| *n <= MAX_JSON)
                .ok_or(-75)?;
            Ok(())
        };
        self.book()
            .write(sources(&self.raw), self.deep, target, &mut fill)?;
        let mut bytes = Bytes::zeroed(length)?;
        let mut at = 0;
        self.book()
            .write(sources(&self.raw), self.deep, target, |s| {
                bytes[at..at + s.len()].copy_from_slice(s);
                at += s.len();
                Ok(())
            })?;
        if at != length {
            return Err(BAD);
        }
        Ok(bytes)
    }
    /// Only the native service owns uninstallation. If it needs a hidden
    /// record back in the active file, keep the hidden intent in KH01 in the
    /// same transaction. A declined or interrupted request must not make a
    /// previously hidden app visible. The native hidden bit remains set.
    pub fn prepare_uninstall(&mut self, selected: u64) -> Result<()> {
        self.writable()?;
        // Stock removal briefly publishes the entry. Require the owner to
        // withdraw its rule before the manager can run that operation.
        if self
            .book()
            .entries()
            .iter()
            .enumerate()
            .any(|(i, r)| selected & bit(i) != 0 && r.scoped)
        {
            return Err(-13);
        }
        if !self
            .book()
            .entries()
            .iter()
            .enumerate()
            .any(|(i, row)| selected & bit(i) != 0 && row.source == 1)
        {
            return self.check();
        }
        let mut keep = Bytes::zeroed(prefs::KEEP_LEN)?;
        prefs::encode(self.book(), &self.raw[2], HIDDEN, false, &[], &mut keep)?;
        for i in 0..self.book().count {
            if selected & bit(i) != 0 {
                self.book_mut().rows[i].entry.flags &= !HIDDEN;
            }
        }
        let plan = [
            Some(self.encode(0)?),
            Some(self.encode(1)?),
            Some(keep),
            None,
            None,
            None,
        ];
        journal::commit(&self.raw, &plan)
    }
    pub fn finish_uninstall(&self, removed: &[Package]) -> Result<()> {
        if removed.iter().any(|pkg| self.book().find(pkg).is_some()) {
            return Err(STALE);
        }
        self.save_except(
            true,
            !removed.is_empty() && !self.raw[3].is_empty(),
            false,
            removed,
            None,
            &mut |_| Ok(None),
        )
    }
    pub fn save(&self, visibility: bool, exclude: bool, mode: bool) -> Result<()> {
        self.save_except(visibility, exclude, mode, &[], None, &mut |_| Ok(None))
    }
    /// Ask only about user quick apps. The caller supplies a yes/no policy,
    /// never a destination, a JSON record or a filename.
    #[cfg(test)]
    pub fn scope(
        &mut self,
        requested: impl FnMut(&Package) -> Result<bool>,
        record: Option<(&[u8], &[u8])>,
    ) -> Result<bool> {
        self.scope_with(requested, record, &mut |_| Ok(None))
    }
    pub fn scope_with(
        &mut self,
        mut requested: impl FnMut(&Package) -> Result<bool>,
        record: Option<(&[u8], &[u8])>,
        capture: &mut Capture<'_>,
    ) -> Result<bool> {
        self.writable()?;
        let mut changed = false;
        for i in 0..self.book().count {
            let row = &mut self.book_mut().rows[i];
            if row.entry.locked() {
                continue;
            }
            let next = requested(&row.entry.package)?;
            changed |= row.scoped != next;
            row.scoped = next;
        }
        if changed || self.needs_migration() || record.is_some() {
            self.save_except(true, false, false, &[], record, capture)?;
        }
        Ok(changed)
    }
    fn save_except(
        &self,
        visibility: bool,
        exclude: bool,
        mode: bool,
        removed: &[Package],
        record: Option<(&[u8], &[u8])>,
        capture: &mut Capture<'_>,
    ) -> Result<()> {
        self.writable()?;
        let mut plan = [const { None }; COUNT];
        if visibility {
            if !self.raw[5].is_empty() || self.book().entries().iter().any(|r| r.scoped) {
                plan[5] = Some(encode_scope(self.book(), &self.raw[5], capture)?);
            }
            if self.needs_migration() {
                plan[0] = Some(self.encode(0)?);
                plan[1] = Some(self.encode(1)?);
            }
            if !self.raw[2].is_empty()
                || !self.deep && self.book().entries().iter().any(|r| r.entry.hidden())
            {
                let mut out = Bytes::zeroed(prefs::KEEP_LEN)?;
                prefs::encode(
                    self.book(),
                    &self.raw[2],
                    HIDDEN,
                    self.deep,
                    removed,
                    &mut out,
                )?;
                plan[2] = Some(out);
            }
        }
        if exclude {
            let mut out = Bytes::zeroed(prefs::EXCL_LEN)?;
            prefs::encode(
                self.book(),
                &self.raw[3],
                EXCLUDED,
                self.deep,
                removed,
                &mut out,
            )?;
            plan[3] = Some(out);
        }
        if mode {
            let mut out = Bytes::zeroed(2)?;
            out.copy_from_slice(if self.deep { b"20" } else { b"21" });
            plan[4] = Some(out);
        }
        // Publish the destination before removing a manually hidden entry.
        let hiding = visibility && self.book().entries().iter().any(|r| {
            r.source == 0 && r.destination(self.deep) == 1
        });
        journal::publish_catalog(&self.raw, &plan, record, hiding)
    }
}
