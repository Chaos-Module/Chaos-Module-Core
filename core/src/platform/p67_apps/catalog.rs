// SPDX-License-Identifier: Apache-2.0
//! The native application service stores a JSON object per quick app. The two
//! files may have different root metadata. Never rebuild records from labels.
use super::{json::Value, Result, BAD};
pub(super) const LIMIT: usize = 64;
pub(super) const MAX_JSON: usize = 65536;
// Read-only pages can inspect a larger, bounded file. Writers retain the
// original 64 KiB / 64 record limits, including after mode migration.
pub(super) const MAX_VIEW: usize = 2 * MAX_JSON;
pub(super) const TRUNCATED: u32 = 64;
pub(super) const DUPLICATE: u32 = 128;
pub(super) const OVERSIZE: u32 = 256;
pub(super) const INVALID_ACTIVE: u32 = 1024;
pub(super) const INVALID_HIDDEN: u32 = 2048;
pub(super) const INVALID_ROW: u32 = 4096;
pub(super) const EMPTY: &[u8] = br#"{"InstalledApps":[]}"#;
pub(super) const HIDDEN: u32 = 1;
pub(super) const EXCLUDED: u32 = 2;
pub(super) const LOCKED: u32 = 4;
pub(super) const NATIVE: u32 = 8;
pub(super) const RESTART: u32 = 16;
pub(super) type Package = [u8; 44];

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Entry {
    pub package: Package,
    pub name: [u8; 64],
    pub version: [u8; 32],
    pub flags: u32,
    pub bytes: u32,
}
impl Entry {
    pub const EMPTY: Self = Self {
        package: [0; 44],
        name: [0; 64],
        version: [0; 32],
        flags: 0,
        bytes: 0,
    };
    pub fn hidden(&self) -> bool {
        self.flags & HIDDEN != 0
    }
    pub fn locked(&self) -> bool {
        self.flags & (LOCKED | NATIVE) != 0
    }
}
#[derive(Clone, Copy)]
pub(super) struct Row {
    pub entry: Entry,
    pub fingerprint: [u8; 20],
    pub signed: bool,
    // Separate from the app manager’s manual HIDDEN preference.
    pub scoped: bool,
    // Offsets in the checked scope file, never native pointers.
    pub receipt: (usize, usize),
    pub source: usize,
    start: usize,
    end: usize,
}
impl Row {
    // A stock rewrite formats fingerprints as uppercase hex, changes field
    // order and can reset installedTimestamp. Never merge those values into
    // the original hidden record. Require the same non-empty release identity.
    pub fn mirrors(&self, other: &Self, sources: [&[u8]; 2]) -> Result<bool> {
        if self.source != 0
            || other.source != 1
            || self.entry.locked()
            || other.entry.locked()
            || self.entry.package != other.entry.package
            || !self.signed
            || !other.signed
            || self.fingerprint != other.fingerprint
            || self.entry.version[0] == 0
            || self.entry.version != other.entry.version
        {
            return Ok(false);
        }
        fn code<'a>(row: &Row, input: &'a [u8]) -> Result<&'a [u8]> {
            let mut version = None;
            let mut hidden = false;
            Value(&input[row.start..row.end]).object(|key, value, _| {
                match key {
                    b"versionCode" => {
                        if version.replace(value.0).is_some()
                            || value.0.len() > 10
                            || !value.0.iter().all(u8::is_ascii_digit)
                        {
                            return Err(BAD);
                        }
                    }
                    b"hideFlag" => hidden = value.boolean()?,
                    _ => {}
                }
                Ok(())
            })?;
            if hidden != (row.source == 1) {
                return Err(BAD);
            }
            version.ok_or(BAD)
        }
        Ok(code(self, sources[0])? == code(other, sources[1])?)
    }
    // Mode changes and automatic reconciliation never move protected rows.
    pub fn destination(&self, deep: bool) -> usize {
        if self.entry.locked() {
            self.source
        } else {
            usize::from(self.scoped || deep && self.entry.hidden())
        }
    }
    const EMPTY: Self = Self {
        entry: Entry::EMPTY,
        fingerprint: [0; 20],
        signed: false,
        scoped: false,
        receipt: (0, 0),
        source: 0,
        start: 0,
        end: 0,
    };
}
pub(super) struct Book {
    pub rows: [Row; LIMIT],
    pub count: usize,
    ranges: [(usize, usize); 2],
}
pub(super) fn name(p: &[u8]) -> &[u8] {
    &p[..p.iter().position(|b| *b == 0).unwrap_or(p.len())]
}
pub(super) fn package_id(s: &[u8]) -> bool {
    (1..44).contains(&s.len())
        && s.split(|c| *c == b'.').all(|part| {
            !part.is_empty()
                && part
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
}
fn score(lang: &[u8]) -> u8 {
    match lang {
        b"zh_CN" | b"zh-CN" | b"zh-Hans" | b"zh" => 4,
        b"defaults" | b"default" => 3,
        b"en" | b"en-US" => 2,
        _ => 1,
    }
}
fn names(v: Value<'_>, label: &mut [u8; 64], rank: &mut u8) -> Result<()> {
    let mut consider = |locale: &[u8], text: Value<'_>| {
        let mut candidate = [0; 64];
        let s = score(locale);
        if s > *rank && text.text(&mut candidate).is_ok() && candidate[0] != 0 {
            *label = candidate;
            *rank = s;
        }
    };
    match v.0[0] {
        b'[' => v.array(|item| {
            if item.0[0] != b'{' {
                return Ok(());
            }
            let mut lang = [0; 16];
            let mut label = None;
            item.object(|key, val, _| {
                match key {
                    b"lang" => {
                        let _ = val.text(&mut lang);
                    }
                    b"value" => label = Some(val),
                    _ => {}
                }
                Ok(())
            })?;
            if let Some(value) = label {
                consider(name(&lang), value);
            }
            Ok(())
        }),
        b'{' => v.object(|key, v, _| {
            consider(key, v);
            Ok(())
        }),
        _ => Ok(()),
    }
}
fn read_fingerprint(v: Value<'_>, out: &mut [u8; 20]) -> Result<bool> {
    let mut hex = [0; 41];
    if v.text(&mut hex)? != 40 {
        return Ok(false);
    }
    for (p, octet) in hex[..40].chunks_exact(2).zip(out) {
        let [a, b] = [p[0], p[1]].map(|b| (b as char).to_digit(16));
        let (Some(a), Some(b)) = (a, b) else {
            return Ok(false);
        };
        *octet = ((a << 4) | b) as u8;
    }
    Ok(true)
}
fn decode(value: Value<'_>, row: &mut Row) -> Result<()> {
    let mut rank = 0;
    let mut seen = 0u8;
    let e = &mut row.entry;
    value.object(|key, val, _| {
        let bit = match key {
            b"package" => 1,
            b"locked" => 2,
            b"fingerprint" => 4,
            b"hideFlag" => 8,
            _ => 0,
        };
        if seen & bit != 0 {
            return Err(BAD);
        }
        seen |= bit;
        match key {
            b"package" => {
                if val.text(&mut e.package)? >= e.package.len() || !package_id(name(&e.package)) {
                    return Err(BAD);
                }
            }
            b"names" => names(val, &mut e.name, &mut rank)?,
            b"label" | b"title" | b"appName" | b"name" if rank == 0 => {
                if val.0[0] == b'{' {
                    names(val, &mut e.name, &mut rank)?;
                } else if val.text(&mut e.name).is_ok() && e.name[0] != 0 {
                    rank = 1;
                }
            }
            b"versionName" | b"version" | b"ver" if key == b"versionName" || e.version[0] == 0 => {
                if val.0[0] == b'"' {
                    let _ = val.text(&mut e.version);
                } else if val.0.iter().all(u8::is_ascii_digit) && val.0.len() < 32 {
                    e.version[..val.0.len()].copy_from_slice(val.0);
                }
            }
            b"locked" => {
                if val.boolean()? {
                    e.flags |= LOCKED;
                }
            }
            b"hideFlag" => {
                val.boolean()?;
            }
            b"fingerprint" if val.0[0] == b'"' => {
                row.signed = read_fingerprint(val, &mut row.fingerprint)?
            }
            _ => {}
        }
        Ok(())
    })?;
    if seen & 1 == 0 {
        return Err(BAD);
    }
    if rank == 0 {
        e.name.fill(0);
        e.name[..44].copy_from_slice(&e.package);
    }
    if matches!(
        name(&e.package),
        b"chaos" | b"com.chaos" | b"com.xiaomi.chaos"
    ) {
        e.flags |= LOCKED;
    }
    Ok(())
}
impl Book {
    #[cfg(test)]
    pub fn empty() -> Self {
        Self {
            rows: [Row::EMPTY; LIMIT],
            count: 0,
            ranges: [(0, 0); 2],
        }
    }
    pub fn entries(&self) -> &[Row] {
        &self.rows[..self.count]
    }
    pub fn find(&self, pkg: &Package) -> Option<usize> {
        self.entries().iter().position(|r| r.entry.package == *pkg)
    }
    // Only for an incomplete display snapshot. Never fabricate a disk span.
    pub fn append_registered(&mut self, package: Package, hidden: bool) {
        if self.count == LIMIT || self.find(&package).is_some() {
            return;
        }
        let mut row = Row::EMPTY;
        row.entry.package = package;
        row.entry.name[..44].copy_from_slice(&package);
        row.entry.flags = LOCKED | if hidden { HIDDEN } else { 0 };
        self.rows[self.count] = row;
        self.count += 1;
    }
    pub fn read(&mut self, sources: [&[u8]; 2]) -> Result<()> {
        match self.inspect(sources)? {
            0 => Ok(()),
            flags if flags & (TRUNCATED | OVERSIZE) != 0 => Err(-75),
            _ => Err(BAD),
        }
    }
    pub fn inspect(&mut self, sources: [&[u8]; 2]) -> Result<u32> {
        self.count = 0;
        let mut issues = 0;
        for (source, input) in sources.into_iter().enumerate() {
            if input.len() > MAX_VIEW {
                return Err(-75);
            }
            if input.len() > MAX_JSON {
                issues |= OVERSIZE;
            }
            let issue = if source == 0 { INVALID_ACTIVE } else { INVALID_HIDDEN };
            // Some export tools add a BOM or C terminator. Keep offsets relative
            // to the original bytes, and never allow this view to be written.
            let body = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
            let body = body.strip_suffix(b"\0").unwrap_or(body);
            if body.len() != input.len() {
                issues |= issue;
            }
            let parsed = Value::parse(body).and_then(|root| {
                let mut array = None;
                root.object(|key, val, _| {
                    if key == b"InstalledApps" && array.replace(val).is_some() {
                        return Err(BAD);
                    }
                    Ok(())
                })?;
                array.filter(|v| v.0.first() == Some(&b'[')).ok_or(BAD)
            });
            let Ok(array) = parsed else {
                // Do not salvage fragments from a malformed JSON document.
                // The other file can still be inspected independently.
                issues |= issue;
                continue;
            };
            let start = array.offset(input);
            self.ranges[source] = (start + 1, start + array.0.len() - 1);
            let mut seen = 0;
            array.array(|obj| {
                seen += 1;
                if seen > LIMIT {
                    issues |= TRUNCATED;
                    return Ok(());
                }
                let mut row = Row::EMPTY;
                row.source = source;
                row.entry.flags = if source == 1 { HIDDEN } else { 0 };
                row.start = obj.offset(input);
                row.end = row.start + obj.0.len();
                if decode(obj, &mut row).is_err() {
                    issues |= INVALID_ROW;
                    // A bad optional field must not conceal a valid identity.
                    // Do not reuse partially decoded flags, signatures or names.
                    let mut pkg = None;
                    let result = obj.object(|key, value, _| {
                        if key == b"package" {
                            let mut id = [0; 44];
                            if pkg.is_some() || value.text(&mut id)? >= id.len() || !package_id(name(&id)) {
                                return Err(BAD);
                            }
                            pkg = Some(id);
                        }
                        Ok(())
                    });
                    let Some(id) = pkg.filter(|_| result.is_ok()) else { return Ok(()) };
                    row = Row::EMPTY;
                    row.source = source;
                    row.entry.package = id;
                    row.entry.name[..44].copy_from_slice(&id);
                    row.entry.flags = LOCKED | if source == 1 { HIDDEN } else { 0 };
                }
                if self.find(&row.entry.package).is_some() {
                    issues |= DUPLICATE;
                    return Ok(());
                }
                // A stock republication can mirror a hidden item after all
                // 64 distinct positions are occupied. Only new IDs overflow.
                if self.count == LIMIT {
                    issues |= TRUNCATED;
                    return Ok(());
                }
                self.rows[self.count] = row;
                self.count += 1;
                Ok(())
            })?;
        }
        Ok(issues)
    }
    /// Keep each file byte-for-byte when membership does not change. When a
    /// record crosses the boundary, adjust only the native visibility field.
    pub fn write(
        &self,
        sources: [&[u8]; 2],
        deep: bool,
        target: usize,
        mut emit: impl FnMut(&[u8]) -> Result<()>,
    ) -> Result<()> {
        let dest = |r: &Row| r.destination(deep);
        let input = sources[target];
        if self.entries().iter().all(|r| dest(r) == r.source) {
            return emit(input);
        }
        let (begin, end) = self.ranges[target];
        emit(&input[..begin])?;
        let mut comma = false;
        for row in self.entries().iter().filter(|r| dest(r) == target) {
            if comma {
                emit(b",")?;
            }
            comma = true;
            let raw = &sources[row.source][row.start..row.end];
            if target == row.source {
                emit(raw)?;
                continue;
            }
            emit(b"{")?;
            let mut sep = false;
            Value(raw).object(|key, _, member| {
                if key != b"hideFlag" {
                    if sep {
                        emit(b",")?;
                    }
                    emit(member)?;
                    sep = true;
                }
                Ok(())
            })?;
            if target == 1 {
                emit(br#","hideFlag":true"#)?;
            }
            emit(b"}")?;
        }
        emit(&input[end..])
    }
}
/// Short-lived visual data only. Validate the full revision before any action.
pub(super) fn preview_fresh(at: u32, now: Option<u32>) -> bool {
    now.is_some_and(|now| now.wrapping_sub(at) < 30_000)
}

#[cfg(test)]
mod tests {
    #[test]
    fn catalog_preview_expires_even_when_owner_ticks_were_paused() {
        assert!(super::preview_fresh(100, Some(30_099)));
        assert!(!super::preview_fresh(100, Some(30_100)));
        assert!(!super::preview_fresh(100, Some(99)));
        assert!(!super::preview_fresh(100, None));
        assert!(super::preview_fresh(u32::MAX - 10, Some(10)));
    }

    use super::*;
    fn encode(book: &Book, src: [&[u8]; 2], deep: bool, target: usize) -> Vec<u8> {
        let mut out = Vec::new();
        book.write(src, deep, target, |s| {
            out.extend_from_slice(s);
            Ok(())
        })
        .unwrap();
        out
    }
    #[test]
    fn migration_preserves_unknown_fields_and_localized_identity() {
        let active=br#"{"rev": 7, "InstalledApps": [ {"package":"com.a","names":[{"lang":"defaults","value":"A"},{"value":"\u4f60\u597d","lang":"zh-CN"}],"versionName":"1.2","x" : ["}"],"fingerprint":"010203040506070809101112131415161718191a"}, {"package":"com.b","locked":true} ],"extra":1}"#;
        let hidden = br#"{"schema":9,"InstalledApps":[]}    "#;
        let mut b = Book::empty();
        b.read([active, hidden]).unwrap();
        assert_eq!(name(&b.rows[0].entry.name), "你好".as_bytes());
        assert!(b.rows[1].entry.locked() && b.rows[0].signed);
        assert_eq!(b.rows[0].fingerprint[19], 26);
        b.rows[0].entry.flags |= HIDDEN;
        assert_eq!(encode(&b, [active, hidden], false, 0), active);
        let a = encode(&b, [active, hidden], true, 0);
        let h = encode(&b, [active, hidden], true, 1);
        assert!(h.ends_with(b"]}    "));
        assert!(String::from_utf8_lossy(&h).contains(r#""x" : ["}"]"#));
        assert!(String::from_utf8_lossy(&h).contains(r#""hideFlag":true"#));
        b.read([&a, &h]).unwrap();
        assert_eq!(b.count, 2);
        assert!(b.rows[1].entry.hidden());
        let restored = encode(&b, [&a, &h], false, 0);
        let cleared = encode(&b, [&a, &h], false, 1);
        assert_eq!(cleared, hidden);
        assert!(!String::from_utf8_lossy(&restored).contains("hideFlag"));
        b.read([&restored, &cleared]).unwrap();
        assert_eq!(b.count, 2);
        assert!(b.rows[1].signed);
    }
    #[test]
    fn no_partial_catalog_on_ambiguous_identity() {
        let mut b = Book::empty();
        for bad in [
            r#"{}"#,
            r#"{"InstalledApps":[],"InstalledApps":[]}"#,
            r#"{"InstalledApps":[{"package":".."}]}"#,
            r#"{"InstalledApps":[{"package":"x","\u0070ackage":"y"}]}"#,
            r#"{"InstalledApps":[{"package":"com.a/b"}]}"#,
            r#"{"InstalledApps":[{"package":"x","locked":"true"}]}"#,
        ] {
            assert_eq!(b.read([bad.as_bytes(), EMPTY]), Err(BAD));
        }
        let doc = br#"{"InstalledApps":[{"package":"com.a"}]}"#;
        assert_eq!(b.read([doc, doc]), Err(BAD));
        let many = (0..65)
            .map(|i| format!(r#"{{"package":"com.a{i}"}}"#))
            .collect::<Vec<_>>()
            .join(",");
        let doc = format!(r#"{{"InstalledApps":[{many}]}}"#);
        assert_eq!(b.read([doc.as_bytes(), EMPTY]), Err(-75));
    }
}
