// SPDX-License-Identifier: Apache-2.0
//! A revision binds bit positions to exactly one on-disk catalog, including
//! exclusion flags. Never use the caller's copy of a package for system calls.
use super::{
    catalog::{name, Book, Package, Row, EMPTY, EXCLUDED, HIDDEN, MAX_JSON},
    journal::{self, Bytes, COUNT},
    prefs, Result, BAD, STALE,
};
use core::mem::{align_of, size_of};
use sha2::{Digest, Sha256};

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
impl Snapshot {
    pub fn load() -> Result<Self> {
        Self::parse(journal::snapshot()?, false, false)
    }
    pub fn listing() -> Result<Self> {
        let (files, invalid) = journal::listing()?;
        Self::parse(files, true, invalid)
    }
    fn parse(raw: [Bytes; COUNT], inspect: bool, invalid: bool) -> Result<Self> {
        let mut issues = if invalid { INVALID_PREFERENCES } else { 0 };
        let mut hash = Sha256::new();
        for file in &raw {
            hash.update((file.len() as u32).to_le_bytes());
            hash.update(&file[..]);
        }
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
            revision: hash.finalize().into(),
        })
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
        )
    }
    pub fn save(&self, visibility: bool, exclude: bool, mode: bool) -> Result<()> {
        self.save_except(visibility, exclude, mode, &[])
    }
    fn save_except(
        &self,
        visibility: bool,
        exclude: bool,
        mode: bool,
        removed: &[Package],
    ) -> Result<()> {
        self.writable()?;
        let mut plan = [const { None }; COUNT];
        if visibility {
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
        journal::commit(&self.raw, &plan)
    }
}
