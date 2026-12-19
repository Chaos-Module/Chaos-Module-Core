//! Authenticated, fixed-root resource delivery for font and icon packages.
//! The Android peer can stream bytes, but it never supplies an install path.

use super::Error;
use crate::{generated_symbols::FS_O_NOFOLLOW, io, platform};
use chaos_sdk::{DirectoryEntry, ENTRY_DIRECTORY};

pub(crate) const STAGE_ROOT: &[u8] = b"/data/chaos/.ccnp-stage\0";
const CHUNK: usize = 2048;
const MAX_TOTAL: u32 = 32 * 1024 * 1024;
const MAX_FILES: u16 = 256;
const FONT_FILE: &[u8] = b"font.ttf";

#[derive(Clone, Copy)]
struct FileState {
    fd: i32,
    name: [u8; 65],
    name_len: usize,
    size: u32,
    expected_crc: u32,
    written: u32,
    crc: u32,
}

pub(crate) struct Transaction {
    token: u32,
    kind: u8,
    package_name: [u8; 13],
    package_name_len: usize,
    expected_files: u16,
    files: u16,
    total: u32,
    done: u32,
    expected_crc: u32,
    crc: u32,
    state: u8,
    file: Option<FileState>,
    has_asset: bool,
    has_animation: bool,
    names: [u32; MAX_FILES as usize],
    name_count: usize,
    base_catalog: [u8; 128],
}

impl Transaction {
    pub(crate) unsafe fn begin(token: u32, data: &[u8]) -> Result<Self, Error> {
        if data.len() < 12 || data.len() > 24 {
            return Err(Error::Bad);
        }
        let kind = data[0];
        let name_len = data[1] as usize;
        if !(1..=12).contains(&name_len) || data.len() != 12 + name_len {
            return Err(Error::Bad);
        }
        let name = &data[2..2 + name_len];
        if !valid_name(name, false) || !(1..=2).contains(&kind) {
            return Err(Error::Bad);
        }
        let count = u16::from_le_bytes([data[2 + name_len], data[3 + name_len]]);
        let total = u32::from_le_bytes(data[4 + name_len..8 + name_len].try_into().unwrap());
        let expected_crc = u32::from_le_bytes(data[8 + name_len..12 + name_len].try_into().unwrap());
        if count == 0 || count > MAX_FILES || total == 0 || total > MAX_TOTAL {
            return Err(Error::TooLarge);
        }
        if kind == 1 && count != 1 {
            return Err(Error::Bad);
        }
        clear_stage();
        if !platform::directory::ensure_directory(STAGE_ROOT) {
            return Err(Error::Io);
        }
        let base_catalog = crate::platform::p67_display::theme::delivery_catalog(kind)
            .map_err(map_error)?;
        let mut package_name = [0; 13];
        package_name[..name_len].copy_from_slice(name);
        Ok(Self {
            token,
            kind,
            package_name,
            package_name_len: name_len,
            expected_files: count,
            files: 0,
            total,
            done: 0,
            expected_crc,
            crc: crc_update(0xffff_ffff, &data[..data.len() - 4]),
            state: 2,
            file: None,
            has_asset: false,
            has_animation: false,
            names: [0; MAX_FILES as usize],
            name_count: 0,
            base_catalog,
        })
    }

    pub(crate) fn token(&self) -> u32 { self.token }
    pub(crate) fn ticket(&self) -> (u32, u8, u32, u32) {
        (self.token, self.state, self.done, self.total)
    }

    pub(crate) unsafe fn open_file(&mut self, data: &[u8]) -> Result<(), Error> {
        if self.file.is_some() || data.len() < 14 {
            return Err(Error::Busy);
        }
        let name_len = u16::from_le_bytes([data[0], data[1]]) as usize;
        let end = 2usize.checked_add(name_len).and_then(|v| v.checked_add(8)).ok_or(Error::Bad)?;
        if name_len == 0 || name_len > 64 || end != data.len() {
            return Err(Error::Bad);
        }
        let name = &data[2..2 + name_len];
        if !valid_file_name(self.kind, name) || self.names[..self.name_count].contains(&hash(name)) {
            return Err(Error::Bad);
        }
        let size = u32::from_le_bytes(data[2 + name_len..6 + name_len].try_into().unwrap());
        let expected_crc = u32::from_le_bytes(data[6 + name_len..10 + name_len].try_into().unwrap());
        let max_size = if self.kind == 1 { MAX_TOTAL } else { 1024 * 1024 };
        if size == 0 || size > max_size || self.done.saturating_add(size) > self.total {
            return Err(Error::TooLarge);
        }
        if self.kind == 1 && name != FONT_FILE {
            return Err(Error::Bad);
        }
        if self.name_count >= self.names.len() {
            return Err(Error::TooLarge);
        }
        let path = stage_path(name)?;
        let fd = open_write(&path).map_err(map_error)?;
        let mut stored = [0; 65];
        stored[..name_len].copy_from_slice(name);
        self.names[self.name_count] = hash(name);
        self.name_count += 1;
        self.crc = crc_update(self.crc, data);
        self.file = Some(FileState {
            fd,
            name: stored,
            name_len,
            size,
            expected_crc,
            written: 0,
            crc: 0xffff_ffff,
        });
        self.state = 5;
        Ok(())
    }

    pub(crate) unsafe fn write(&mut self, data: &[u8]) -> Result<(), Error> {
        // The session has already stripped the four-byte ticket.
        if data.len() < 5 {
            return Err(Error::Bad);
        }
        let offset = u32::from_le_bytes(data[0..4].try_into().unwrap());
        let bytes = &data[4..];
        if bytes.is_empty() || bytes.len() > CHUNK {
            return Err(Error::Bad);
        }
        let file = self.file.as_mut().ok_or(Error::Sequence)?;
        if offset != file.written || bytes.len() as u32 > file.size - file.written {
            return Err(Error::Sequence);
        }
        if !io::fs_write_all(file.fd, bytes) {
            return Err(Error::Io);
        }
        file.written += bytes.len() as u32;
        file.crc = crc_update(file.crc, bytes);
        self.crc = crc_update(self.crc, bytes);
        self.done += bytes.len() as u32;
        Ok(())
    }

    pub(crate) unsafe fn end_file(&mut self) -> Result<(), Error> {
        let file = self.file.take().ok_or(Error::Sequence)?;
        if file.written != file.size || (file.crc ^ 0xffff_ffff) != file.expected_crc {
            let _ = close(file.fd);
            remove_stage_file(&file.name[..file.name_len]);
            return Err(Error::Crc);
        }
        if close(file.fd).is_err() {
            return Err(Error::Io);
        }
        let path = stage_path(&file.name[..file.name_len])?;
        if crate::platform::p67_display::theme::validate_delivery_file(
            self.kind,
            &file.name[..file.name_len],
            &path,
        ).is_err() {
            remove_stage_file(&file.name[..file.name_len]);
            return Err(Error::Bad);
        }
        self.files += 1;
        if self.kind == 1 || file.name[..file.name_len] != b"animations.bin"[..] {
            self.has_asset = true;
        } else {
            self.has_animation = true;
        }
        Ok(())
    }

    pub(crate) unsafe fn commit(mut self) -> Result<(u32, u8, u32, u32), Error> {
        if self.file.is_some() || self.files != self.expected_files || self.done != self.total
            || (self.crc ^ 0xffff_ffff) != self.expected_crc || !self.has_asset
        {
            clear_stage();
            return Err(Error::Sequence);
        }
        // Publish exactly the same NUL-terminated path used for validation.
        let font_path;
        let source = if self.kind == 1 {
            font_path = stage_path(FONT_FILE)?;
            font_path.as_slice()
        } else {
            STAGE_ROOT
        };
        crate::platform::p67_display::theme::publish_delivery(
            self.kind,
            &self.package_name[..self.package_name_len],
            source,
            self.files,
            self.has_asset,
            self.base_catalog,
        ).map_err(map_error)?;
        if self.kind == 1 {
            platform::directory::remove_empty_directory(STAGE_ROOT);
        }
        self.state = 6;
        Ok(self.ticket())
    }

    pub(crate) unsafe fn abort(mut self) -> (u32, u8, u32, u32) {
        if let Some(file) = self.file.take() {
            let _ = close(file.fd);
        }
        clear_stage();
        self.state = 7;
        self.ticket()
    }
}

impl Drop for Transaction {
    fn drop(&mut self) {
        unsafe {
            if let Some(file) = self.file.take() {
                let _ = close(file.fd);
            }
            clear_stage();
        }
    }
}

unsafe fn open_write(path: &[u8]) -> Result<i32, i32> {
    let fd = platform::fs_open(
        path.as_ptr(),
        platform::O_WRONLY | platform::O_CREAT | platform::O_TRUNC | FS_O_NOFOLLOW,
        0o600,
    );
    (fd >= 0).then_some(fd).ok_or(fd)
}

unsafe fn close(fd: i32) -> Result<(), i32> {
    (platform::fs_close(fd) == 0).then_some(()).ok_or(-5)
}

fn map_error(code: i32) -> Error {
    match code {
        -2 => Error::NotFound,
        -13 | -22 => Error::Access,
        -16 => Error::Busy,
        -27 | -28 => Error::TooLarge,
        -17 => Error::Exists,
        _ => Error::Io,
    }
}

fn valid_name(name: &[u8], ascii_only: bool) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.iter().all(|&b| {
            if ascii_only { (33..127).contains(&b) } else { b >= 32 && b != 127 }
        })
        && !name.windows(2).any(|w| w == b"..")
}

fn valid_file_name(kind: u8, name: &[u8]) -> bool {
    if kind == 1 {
        return name == FONT_FILE;
    }
    valid_name(name, true)
        && name.len() > 4
        && name.ends_with(b".bin")
        && name.iter().all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn hash(bytes: &[u8]) -> u32 {
    bytes.iter().fold(2166136261, |h, &b| (h ^ b as u32).wrapping_mul(16777619))
}

fn crc_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 0 { crc >> 1 } else { (crc >> 1) ^ 0xedb8_8320 };
        }
    }
    crc
}

fn stage_path(name: &[u8]) -> Result<[u8; 128], Error> {
    if name.is_empty() || name.len() + STAGE_ROOT.len() >= 128 {
        return Err(Error::TooLarge);
    }
    let mut path = [0; 128];
    let root = &STAGE_ROOT[..STAGE_ROOT.len() - 1];
    path[..root.len()].copy_from_slice(root);
    path[root.len()] = b'/';
    path[root.len() + 1..root.len() + 1 + name.len()].copy_from_slice(name);
    path[root.len() + 1 + name.len()] = 0;
    Ok(path)
}

unsafe fn remove_stage_file(name: &[u8]) {
    if let Ok(path) = stage_path(name) {
        platform::native_modules::unlink_if_present(&path);
    }
}

unsafe fn clear_stage() {
    if platform::directory::directory_exists(STAGE_ROOT) != Some(true) {
        return;
    }
    let mut rows = [DirectoryEntry::EMPTY; 16];
    let mut offset = 0;
    loop {
        let count = platform::directory::read_cube_directory(b"chaos/.ccnp-stage", offset, &mut rows);
        if count <= 0 { break; }
        for row in &rows[..count as usize] {
            let Some(name) = row.name_bytes() else { continue; };
            let Ok(path) = stage_path(name) else { continue; };
            if row.kind != ENTRY_DIRECTORY {
                platform::native_modules::unlink_if_present(&path);
            }
        }
        if count < rows.len() as i32 { break; }
        offset += count as u32;
    }
    platform::directory::remove_empty_directory(STAGE_ROOT);
}

