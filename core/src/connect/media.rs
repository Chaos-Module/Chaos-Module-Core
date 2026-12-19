// SPDX-License-Identifier: Apache-2.0
//! Read-only projection of completed captures for a separately approved CCN1 session.
//! Never expose the backing directories themselves or use a peer-supplied VFS path.

use super::Error;
use crate::platform::{directory, p67_storage::File, O_RDONLY};
use chaos_sdk::{DirectoryEntry, ENTRY_FILE};

const MAX_ROWS: usize = 4096;

fn folder(path: &[u8]) -> Result<&'static [u8], Error> {
    match path {
        b"/data/chaos/media" => Ok(b"chaos/media"),
        b"/data/offlinelog" => Ok(b"offlinelog"),
        _ => Err(Error::Access),
    }
}

fn decimal(bytes: &[u8]) -> Option<u32> {
    if !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    core::str::from_utf8(bytes).ok()?.parse().ok()
}

fn valid_day(value: u32) -> bool {
    if value == 0 {
        return true;
    } // Capture with an unset clock.
    let year = value / 10000;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match value / 100 % 100 {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    year > 0 && (1..=days).contains(&(value % 100))
}

// Current Core timestamps and the two Shot/Rec generations. An extension
// alone is never a grant, in particular for files under /data/offlinelog.
fn capture(name: &[u8]) -> bool {
    let Some(dot) = name.iter().rposition(|b| *b == b'.') else {
        return false;
    };
    let (stem, ext) = name.split_at(dot);
    let (numbered, old): (&[u8], &[u8]) = match ext {
        b".png" | b".bmp" => (b"Chaos-Shot-", b"chaos-shot-"),
        b".gif" | b".apng" => (b"Chaos-Rec-", b"chaos-rec-"),
        _ => return false,
    };
    if let Some(body) = stem.strip_prefix(numbered) {
        return (11..=19).contains(&body.len())
            && body[8] == b'-'
            && decimal(&body[..8]).is_some_and(valid_day)
            && (body.len() == 11 || body[9] != b'0')
            && decimal(&body[9..]).is_some_and(|n| n > 0);
    }
    if let Some(body) = stem.strip_prefix(old) {
        return body.len() == 17
            && body[8] == b'-'
            && body[..8]
                .iter()
                .chain(&body[9..])
                .all(u8::is_ascii_hexdigit);
    }
    stem.strip_prefix(b"chaos-").is_some_and(|stamp| {
        stamp.len() == 13
            && decimal(&stamp[..10]).is_some()
            && stamp[10..].iter().all(u8::is_ascii_digit)
    })
}

fn status(code: i32) -> Error {
    if code == -2 {
        Error::NotFound
    } else {
        Error::Io
    }
}

pub(crate) struct Reader {
    file: File,
    size: u32,
    position: Option<u32>,
}

impl Reader {
    fn checked(path: &[u8], name: &[u8]) -> Result<Self, Error> {
        let file = File::open(path, O_RDONLY).map_err(status)?;
        let size = u32::try_from(file.seek(0, 2).map_err(status)?).map_err(|_| Error::TooLarge)?;
        let mut h = [0u8; 30];
        if size < h.len() as u32 {
            return Err(Error::Access);
        }
        file.seek(0, 0).map_err(status)?;
        file.read(&mut h).map_err(status)?;
        let valid = if name.ends_with(b".bmp") {
            h.starts_with(b"BM")
                && h[2..6] == size.to_le_bytes()
                && size > 54
                && h[10..18] == [54, 0, 0, 0, 40, 0, 0, 0]
                && h[26..30] == [1, 0, 24, 0]
        } else if name.ends_with(b".gif") {
            h.starts_with(b"GIF89a")
        } else {
            h.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        };
        if !valid {
            return Err(Error::Access);
        }
        Ok(Self {
            file,
            size,
            position: Some(h.len() as u32),
        })
    }

    pub(super) fn len(&self) -> u32 {
        self.size
    }

    pub(super) fn read(&mut self, offset: u32, out: &mut [u8]) -> Result<usize, Error> {
        let left = self.size.checked_sub(offset).ok_or(Error::Bad)?;
        let count = out.len().min(left as usize);
        if count == 0 {
            return Ok(0);
        }
        // A short/error read may move the VFS cursor. Re-seek on retries.
        if self.position.take() != Some(offset) {
            self.file.seek(offset as usize, 0).map_err(status)?;
        }
        self.file.read(&mut out[..count]).map_err(status)?;
        self.position = Some(offset + count as u32);
        Ok(count)
    }
}

// Keep one directory descriptor for the entire pass. All prefixes are checked
// with O_NOFOLLOW. Only an ENTRY_FILE from that stream can reach File::open,
// which also uses O_NOFOLLOW. Both descriptors close on every return path.
fn scan(
    path: &[u8],
    wanted: Option<&[u8]>,
    mut visit: impl FnMut(&[u8], Reader) -> Result<(), Error>,
) -> Result<(), Error> {
    let relative = folder(path)?;
    let (fd, mut absolute, end) = match directory::open_data_directory_status(relative, true) {
        Err(-2) => return Ok(()), // The capture producer creates this directory on demand.
        result => result.map_err(status)?,
    };
    let _directory = File(fd);
    absolute[end] = b'/';
    let mut entry = DirectoryEntry::EMPTY;
    for index in 0..=MAX_ROWS {
        if directory::read_entries(fd, 0, core::slice::from_mut(&mut entry)).map_err(status)? == 0 {
            return Ok(());
        }
        if index == MAX_ROWS {
            return Err(Error::TooLarge);
        }
        let name = entry.name_bytes().ok_or(Error::Io)?;
        if entry.kind != ENTRY_FILE || wanted.is_some_and(|n| n != name) || !capture(name) {
            continue;
        }
        let stop = end + 1 + name.len();
        absolute[end + 1..stop].copy_from_slice(name);
        absolute[stop] = 0;
        match Reader::checked(&absolute[..=stop], name) {
            Ok(reader) => visit(name, reader)?,
            Err(Error::Access | Error::NotFound) if wanted.is_none() => continue,
            Err(err) => return Err(err),
        }
        if wanted.is_some() {
            return Ok(());
        }
    }
    Err(Error::TooLarge)
}

pub(super) fn open(path: &[u8]) -> Result<Reader, Error> {
    let slash = path.iter().rposition(|&c| c == b'/').ok_or(Error::Access)?;
    let name = &path[slash + 1..];
    if !capture(name) {
        return Err(Error::Access);
    }
    let mut found = None;
    scan(&path[..slash], Some(name), |_, reader| {
        found = Some(reader);
        Ok(())
    })?;
    found.ok_or(Error::NotFound)
}

pub(super) fn stat(path: &[u8]) -> Result<(bool, u32), Error> {
    if matches!(path, b"/data" | b"/data/chaos") || folder(path).is_ok() {
        return Ok((true, 0));
    }
    open(path).map(|reader| (false, reader.len()))
}

pub(super) fn list(path: &[u8], offset: u32, limit: u8, out: &mut [u8]) -> Result<usize, Error> {
    if !(1..=16).contains(&limit) || offset > u16::MAX as u32 || out.len() < 6 {
        return Err(Error::Bad);
    }
    let mut total = 0u16;
    let mut count = 0u16;
    let mut used = 6;
    let mut add = |name: &[u8], directory: bool, size: u32| {
        let index = total;
        total += 1;
        if index < offset as u16 || count == limit as u16 {
            return Ok(());
        }
        let n = name.len();
        let row = out.get_mut(used..used + n + 10).ok_or(Error::TooLarge)?;
        row[0] = n as u8;
        row[1..=n].copy_from_slice(name);
        row[n + 1] = u8::from(directory);
        row[n + 2..n + 6].copy_from_slice(&size.to_le_bytes());
        row[n + 6..].fill(0); // VFS directory records do not carry modification time.
        used += row.len();
        count += 1;
        Ok(())
    };
    match path {
        b"/data" => {
            add(b"chaos", true, 0)?;
            add(b"offlinelog", true, 0)?;
        }
        b"/data/chaos" => add(b"media", true, 0)?,
        _ => scan(path, None, |name, reader| add(name, false, reader.len()))?,
    }
    out[..2].copy_from_slice(&total.to_le_bytes());
    out[2..4].copy_from_slice(&(offset as u16).to_le_bytes());
    out[4..6].copy_from_slice(&count.to_le_bytes());
    Ok(used)
}
