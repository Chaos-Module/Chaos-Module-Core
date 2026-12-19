//! Access the Cube worker's existing files from a single ChaosConnect carrier.

#[cfg(all(not(chaos_lvgl8), chaos_target_generated))]
use super::serial::Carrier;
use super::{Error, Mailbox, Mailboxes};
#[cfg(all(not(chaos_lvgl8), chaos_target_generated))]
use crate::cube_intake::connect_module;
use crate::{
    cube_intake::connect_mailbox,
    generated_symbols::FS_O_NOFOLLOW,
    io, platform,
    platform::native_modules::{missing_file, rename_path, unlink_if_present},
};
#[cfg(any(chaos_scoped_files, chaos_surface_services))]
use chaos_sdk::{valid_data_relative_path, DirectoryEntry, ENTRY_DIRECTORY};
#[cfg(any(chaos_scoped_files, chaos_surface_services))]
use core::mem;

#[cfg(chaos_application_service)]
#[path = "media.rs"]
mod media;

const STAGE: &[u8] = b"/data/chaos/cube-connect.upload\0";
const READ: i32 = platform::O_RDONLY | FS_O_NOFOLLOW;
const WRITE: i32 = platform::O_WRONLY | platform::O_CREAT | platform::O_TRUNC | FS_O_NOFOLLOW;
const SNAPSHOT_LIMIT: usize = 8192;
#[cfg(any(chaos_scoped_files, chaos_surface_services))]
const FILE_LIMIT: u32 = 32 * 1024 * 1024;

pub(crate) enum Reader {
    Snapshot,
    #[cfg(chaos_application_service)]
    Media(media::Reader),
    #[cfg(any(chaos_scoped_files, chaos_surface_services))]
    File(crate::platform::p67_storage::File),
}

impl Default for Reader {
    fn default() -> Self {
        Self::Snapshot
    }
}

pub(crate) struct DeviceMailboxes {
    snapshot: [u8; SNAPSHOT_LIMIT + 1],
    length: usize,
    #[cfg(chaos_application_service)]
    terminal: Option<(u32, crate::platform::terminal::Session)>,
    #[cfg(chaos_application_service)]
    next_terminal_lease: u32,
    #[cfg(chaos_application_service)]
    delivery: Option<super::delivery::Transaction>,
    #[cfg(chaos_application_service)]
    next_delivery_token: u32,
}

impl DeviceMailboxes {
    /// Plain constructor for carriers that build their own session.
    pub(crate) const fn new() -> Self {
        Self {
            snapshot: [0; SNAPSHOT_LIMIT + 1],
            length: 0,
            #[cfg(chaos_application_service)]
            terminal: None,
            #[cfg(chaos_application_service)]
            next_terminal_lease: 1,
            #[cfg(chaos_application_service)]
            delivery: None,
            #[cfg(chaos_application_service)]
            next_delivery_token: 1,
        }
    }

    // One authenticated connection owns STAGE and this snapshot. The carrier
    // allocates the session off the stack of the firmware Bluetooth callback.
    #[cfg(all(not(chaos_lvgl8), chaos_target_generated))]
    pub(crate) const fn carrier() -> Carrier<'static, Self> {
        Carrier::new(Self::new(), &connect_module)
    }

    fn read_snapshot(&mut self, path: Mailbox) -> Result<usize, Error> {
        let path = connect_mailbox(path).ok_or(Error::Access)?;
        let fd = open(path, READ)?;
        let mut size = 0;
        let result = loop {
            let rest = &mut self.snapshot[size..];
            let read =
                unsafe { platform::fs_read(fd, rest.as_mut_ptr().cast(), rest.len() as u32) };
            if read < 0 || read as usize > rest.len() {
                break Err(Error::Io);
            }
            if read == 0 {
                break Ok(size);
            }
            size += read as usize;
            if size > SNAPSHOT_LIMIT {
                break Err(Error::TooLarge);
            }
        };
        close(fd).and(result)
    }
}

#[cfg(chaos_application_service)]
impl DeviceMailboxes {
    fn delivery_mut(&mut self, token: u32) -> Result<&mut super::delivery::Transaction, Error> {
        let transaction = self.delivery.as_mut().ok_or(Error::NotFound)?;
        if transaction.token() != token { return Err(Error::Sequence); }
        Ok(transaction)
    }
}

impl Mailboxes for DeviceMailboxes {
    type Reader = Reader;
    type Stage = Option<i32>;

    #[cfg(chaos_application_service)]
    const MEDIA: bool = true;
    #[cfg(chaos_application_service)]
    const SELECTABLE: u8 = super::grants::ENABLED;
    #[cfg(chaos_application_service)]
    const TERMINAL: bool = true;
    #[cfg(chaos_application_service)]
    const DELIVERY: bool = true;
    // File grants need the seekable storage backend. Mailbox transfers
    // and local directory browsing use only sequential reads.
    #[cfg(any(chaos_scoped_files, chaos_surface_services))]
    const FILES: bool = true;

    #[cfg(chaos_application_service)]
    fn revoke_services(&mut self) {
        if let Some((_, session)) = self.terminal.take() {
            let _ = session.interrupt();
            let _ = session.reap();
        }
        if let Some(transaction) = self.delivery.take() {
            let _ = unsafe { transaction.abort() };
        }
    }

    #[cfg(chaos_application_service)]
    fn delivery_begin(&mut self, data: &[u8]) -> Result<(u32, u8, u32, u32), Error> {
        if self.delivery.is_some() {
            return Err(Error::Busy);
        }
        let mut token = self.next_delivery_token;
        if token == 0 { token = 1; }
        self.next_delivery_token = token.wrapping_add(1).max(1);
        let transaction = unsafe { super::delivery::Transaction::begin(token, data)? };
        let ticket = transaction.ticket();
        self.delivery = Some(transaction);
        Ok(ticket)
    }

    #[cfg(chaos_application_service)]
    #[cfg(chaos_application_service)]
    fn delivery_status(&mut self, token: u32) -> Result<(u32, u8, u32, u32), Error> {
        Ok(self.delivery_mut(token)?.ticket())
    }

    #[cfg(chaos_application_service)]
    fn delivery_open_file(&mut self, token: u32, data: &[u8]) -> Result<(u32, u8, u32, u32), Error> {
        let transaction = self.delivery_mut(token)?;
        unsafe { transaction.open_file(data)?; }
        Ok(transaction.ticket())
    }

    #[cfg(chaos_application_service)]
    fn delivery_write(&mut self, token: u32, data: &[u8]) -> Result<(u32, u8, u32, u32), Error> {
        let transaction = self.delivery_mut(token)?;
        unsafe { transaction.write(data)?; }
        Ok(transaction.ticket())
    }

    #[cfg(chaos_application_service)]
    fn delivery_end_file(&mut self, token: u32) -> Result<(u32, u8, u32, u32), Error> {
        let transaction = self.delivery_mut(token)?;
        unsafe { transaction.end_file()?; }
        Ok(transaction.ticket())
    }

    #[cfg(chaos_application_service)]
    fn delivery_commit(&mut self, token: u32) -> Result<(u32, u8, u32, u32), Error> {
        if self.delivery.as_ref().is_none_or(|v| v.token() != token) {
            return Err(Error::Sequence);
        }
        let transaction = self.delivery.take().ok_or(Error::NotFound)?;
        unsafe { transaction.commit() }
    }

    #[cfg(chaos_application_service)]
    fn delivery_abort(&mut self, token: u32) -> Result<(u32, u8, u32, u32), Error> {
        if self.delivery.as_ref().is_none_or(|v| v.token() != token) {
            return Err(Error::Sequence);
        }
        let transaction = self.delivery.take().ok_or(Error::NotFound)?;
        Ok(unsafe { transaction.abort() })
    }

    #[cfg(chaos_application_service)]
    fn nsh_open(&mut self) -> Result<(u32, u8, i32), Error> {
        if let Some((lease, _)) = self.terminal.as_ref() {
            return Ok((*lease, 2, 0));
        }
        let session = crate::platform::terminal::Session::open().map_err(status)?;
        let mut lease = self.next_terminal_lease;
        if lease == 0 { lease = 1; }
        self.next_terminal_lease = lease.wrapping_add(1).max(1);
        self.terminal = Some((lease, session));
        Ok((lease, 2, 0))
    }

    #[cfg(chaos_application_service)]
    fn nsh_write(&mut self, lease: u32, bytes: &[u8]) -> Result<(), Error> {
        let Some((current, session)) = self.terminal.as_ref() else {
            return Err(Error::Sequence);
        };
        if *current != lease { return Err(Error::Sequence); }
        let written = session.write(bytes);
        if written == bytes.len() as i32 { Ok(()) } else { Err(status(written)) }
    }

    #[cfg(chaos_application_service)]
    fn nsh_read(&mut self, lease: u32, out: &mut [u8]) -> Result<(u8, i32, usize), Error> {
        let Some((current, session)) = self.terminal.as_ref() else {
            return Err(Error::Sequence);
        };
        if *current != lease { return Err(Error::Sequence); }
        let read = session.read(out);
        if read > 0 { return Ok((2, 0, read as usize)); }
        if read == 0 {
            if let Some((_, session)) = self.terminal.take() {
                let _ = session.reap();
            }
            return Ok((3, 0, 0));
        }
        if read == -11 { Ok((2, 0, 0)) } else { Ok((4, read, 0)) }
    }

    #[cfg(chaos_application_service)]
    fn nsh_close(&mut self, lease: u32) -> Result<(), Error> {
        let Some((current, session)) = self.terminal.take() else {
            return Err(Error::Sequence);
        };
        if current != lease {
            self.terminal = Some((current, session));
            return Err(Error::Sequence);
        }
        let _ = session.interrupt();
        let _ = session.reap();
        Ok(())
    }

    #[cfg(chaos_application_service)]
    fn list_media(
        &mut self,
        path: &[u8],
        offset: u32,
        limit: u8,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        media::list(path, offset, limit, out)
    }

    #[cfg(chaos_application_service)]
    fn stat_media(&mut self, path: &[u8]) -> Result<(bool, u32), Error> {
        media::stat(path)
    }

    #[cfg(chaos_application_service)]
    fn open_media(&mut self, path: &[u8]) -> Result<(Self::Reader, u32), Error> {
        let reader = media::open(path)?;
        let length = reader.len();
        Ok((Reader::Media(reader), length))
    }

    #[cfg(any(chaos_scoped_files, chaos_surface_services))]
    fn list_files(
        &mut self,
        path: &[u8],
        offset: u32,
        limit: u8,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        list_files(path, offset, limit, out)
    }

    #[cfg(any(chaos_scoped_files, chaos_surface_services))]
    fn stat_file(&mut self, path: &[u8]) -> Result<(bool, u32, u32), Error> {
        stat_file(path)
    }

    #[cfg(any(chaos_scoped_files, chaos_surface_services))]
    fn open_file(&mut self, path: &[u8]) -> Result<(Self::Reader, u32), Error> {
        let relative = relative(path)?;
        let file = crate::platform::directory::open_data_file(relative, READ)
            .map_err(status)?;
        let size = u32::try_from(file.seek(0, 2).map_err(status)?).map_err(|_| Error::TooLarge)?;
        file.seek(0, 0).map_err(status)?;
        self.length = size as usize;
        Ok((Reader::File(file), size))
    }

    #[cfg(any(chaos_scoped_files, chaos_surface_services))]
    fn remove_file(&mut self, path: &[u8], directory: bool) -> Result<(), Error> {
        remove_file(path, directory)
    }

    #[cfg(any(chaos_scoped_files, chaos_surface_services))]
    fn mkdir_file(&mut self, path: &[u8]) -> Result<(), Error> {
        mkdir_file(path)
    }

    #[cfg(any(chaos_scoped_files, chaos_surface_services))]
    fn rename_file(&mut self, from: &[u8], to: &[u8]) -> Result<(), Error> {
        rename_file(from, to)
    }

    #[cfg(any(chaos_scoped_files, chaos_surface_services))]
    fn copy_file(&mut self, from: &[u8], to: &[u8], overwrite: bool) -> Result<(), Error> {
        copy_file(from, to, overwrite)
    }

    #[cfg(any(chaos_scoped_files, chaos_surface_services))]
    fn stage_file(&mut self, path: &[u8], expected: u32, overwrite: bool) -> Result<Self::Stage, Error> {
        let relative = relative(path)?;
        if !write_allowed(relative) || expected > FILE_LIMIT {
            return Err(Error::Access);
        }
        if !overwrite && stat_file(path).is_ok() {
            return Err(Error::Exists);
        }
        self.stage()
    }

    #[cfg(any(chaos_scoped_files, chaos_surface_services))]
    fn publish_file(&mut self, stage: &mut Self::Stage, path: &[u8]) -> Result<(), Error> {
        let relative = relative(path)?;
        if !write_allowed(relative) {
            return Err(Error::Access);
        }
        let absolute = crate::platform::directory::data_file_path(relative).map_err(status)?;
        if let Some(fd) = stage.take() {
            close(fd)?;
        }
        if rename_path(STAGE, &absolute) {
            Ok(())
        } else {
            Err(Error::Io)
        }
    }

    fn size(&mut self, path: Mailbox) -> Result<u32, Error> {
        if matches!(path, Mailbox::Incoming(_)) {
            return Err(Error::Access);
        }
        let fd = open(connect_mailbox(path).ok_or(Error::Access)?, READ)?;
        let mut bytes = [0u8; 128];
        let mut size = 0usize;
        let result = loop {
            let length =
                unsafe { platform::fs_read(fd, bytes.as_mut_ptr().cast(), bytes.len() as u32) };
            if length < 0 || length as usize > bytes.len() {
                break Err(Error::Io);
            }
            if length == 0 {
                break Ok(size as u32);
            }
            size += length as usize;
            if size > SNAPSHOT_LIMIT {
                break Err(Error::TooLarge);
            }
        };
        close(fd).and(result)
    }

    fn open(&mut self, path: Mailbox) -> Result<(Self::Reader, u32), Error> {
        self.length = self.read_snapshot(path)?;
        Ok((Reader::Snapshot, self.length as u32))
    }

    fn read(
        &mut self,
        _reader: &mut Self::Reader,
        offset: u32,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        match _reader {
            #[cfg(chaos_application_service)]
            Reader::Media(reader) => reader.read(offset, out),
            #[cfg(any(chaos_scoped_files, chaos_surface_services))]
            Reader::File(file) => {
                if file.seek(offset as usize, 0).map_err(status)? != offset as usize {
                    return Err(Error::Io);
                }
                let count = out.len().min(self.length.saturating_sub(offset as usize));
                if count == 0 { return Ok(0); }
                let mut read = 0;
                while read < count {
                    let n = unsafe { platform::fs_read(file.0, out[read..count].as_mut_ptr().cast(), (count-read) as u32) };
                    if n <= 0 || n as usize > count-read { return Err(Error::Io); }
                    read += n as usize;
                }
                Ok(read)
            }
            Reader::Snapshot => {
                let start = offset as usize;
                let bytes = self.snapshot.get(start..self.length).ok_or(Error::Bad)?;
                let count = bytes.len().min(out.len());
                out[..count].copy_from_slice(&bytes[..count]);
                Ok(count)
            }
        }
    }

    fn close(&mut self, _: Self::Reader) {
        self.length = 0;
    }

    fn stage(&mut self) -> Result<Self::Stage, Error> {
        if !unlink_if_present(STAGE) {
            return Err(Error::Io);
        }
        open(STAGE, WRITE).map(Some)
    }

    fn append(&mut self, stage: &mut Self::Stage, bytes: &[u8]) -> Result<(), Error> {
        let fd = stage.ok_or(Error::Sequence)?;
        if unsafe { io::fs_write_all(fd, bytes) } {
            Ok(())
        } else {
            Err(Error::Io)
        }
    }

    fn publish(&mut self, stage: &mut Self::Stage, destination: Mailbox) -> Result<(), Error> {
        let path = connect_mailbox(destination).ok_or(Error::Access)?;
        match open(path, READ) {
            Ok(fd) => {
                close(fd)?;
                return Err(Error::Exists);
            }
            Err(Error::NotFound) => (),
            Err(error) => return Err(error),
        }
        if let Some(fd) = stage.take() {
            close(fd)?;
        }
        if rename_path(STAGE, path) {
            #[cfg(chaos_application_service)]
            crate::cube_intake::connect_published(destination);
            Ok(())
        } else {
            Err(Error::Io)
        }
    }

    fn discard(&mut self, stage: Self::Stage) {
        if let Some(fd) = stage {
            let _ = close(fd);
        }
        unlink_if_present(STAGE);
    }
}

fn open(path: &[u8], flags: i32) -> Result<i32, Error> {
    let fd = unsafe { platform::fs_open(path.as_ptr(), flags, 0o600) };
    if fd >= 0 {
        Ok(fd)
    } else if missing_file(fd) {
        Err(Error::NotFound)
    } else {
        Err(Error::Io)
    }
}

fn close(fd: i32) -> Result<(), Error> {
    if unsafe { platform::fs_close(fd) } == 0 {
        Ok(())
    } else {
        Err(Error::Io)
    }
}

#[cfg(any(chaos_scoped_files, chaos_surface_services))]
fn status(code: i32) -> Error {
    match code {
        -2 => Error::NotFound,
        -13 | -22 => Error::Access,
        -16 => Error::Busy,
        -27 | -28 => Error::TooLarge,
        _ => Error::Io,
    }
}

#[cfg(any(chaos_scoped_files, chaos_surface_services))]
fn relative(path: &[u8]) -> Result<&[u8], Error> {
    let relative = if path == b"/data" {
        &[][..]
    } else {
        path.strip_prefix(b"/data/").ok_or(Error::Access)?
    };
    if !valid_data_relative_path(relative) {
        return Err(Error::Access);
    }
    Ok(relative)
}

#[cfg(any(chaos_scoped_files, chaos_surface_services))]
fn write_allowed(path: &[u8]) -> bool {
    // Preserve the module namespace even for file operations on its parent.
    if path == b"chaos" || super::cube_relative(path) {
        return false;
    }
    let mut components = path.split(|&byte| byte == b'/');
    let Some(first) = components.next() else { return false; };
    if matches!(first, b"cube" | b"rc.d" | b"app" | b"system" | b"firmware") {
        return false;
    }
    if first == b"chaos" {
        if let Some(second) = components.next() {
            if matches!(second, b"assets" | b"cube" | b"connect" | b"core" | b"font" | b"icons") {
                return false;
            }
        }
    }
    true
}

#[cfg(any(chaos_scoped_files, chaos_surface_services))]
fn child_path(parent: &[u8], name: &[u8]) -> Result<[u8; chaos_sdk::DATA_RELATIVE_PATH_BYTES], Error> {
    if name.is_empty() || parent.len() + name.len() + usize::from(!parent.is_empty()) > chaos_sdk::DATA_RELATIVE_PATH_BYTES {
        return Err(Error::TooLarge);
    }
    let mut out = [0; chaos_sdk::DATA_RELATIVE_PATH_BYTES];
    let mut n = 0;
    if !parent.is_empty() {
        out[..parent.len()].copy_from_slice(parent);
        n = parent.len();
        out[n] = b'/';
        n += 1;
    }
    out[n..n + name.len()].copy_from_slice(name);
    Ok(out)
}

#[cfg(any(chaos_scoped_files, chaos_surface_services))]
fn entry_size(parent: &[u8], entry: &DirectoryEntry) -> Result<u32, Error> {
    if entry.kind == ENTRY_DIRECTORY {
        return Ok(0);
    }
    let name = entry.name_bytes().ok_or(Error::Io)?;
    let path = child_path(parent, name)?;
    let file = crate::platform::directory::open_data_file(&path[..path.iter().position(|&v| v == 0).unwrap_or(path.len())], READ)
        .map_err(status)?;
    u32::try_from(file.seek(0, 2).map_err(status)?).map_err(|_| Error::TooLarge)
}

#[cfg(any(chaos_scoped_files, chaos_surface_services))]
fn scan_directory(path: &[u8], mut visit: impl FnMut(&DirectoryEntry, u16) -> Result<(), Error>) -> Result<u16, Error> {
    let (fd, _, _) = crate::platform::directory::open_data_directory_status(path, true).map_err(status)?;
    let result = (|| {
        let mut total: u16 = 0;
        loop {
            let mut row = DirectoryEntry::EMPTY;
            let n = crate::platform::directory::read_entries(fd, 0, core::slice::from_mut(&mut row)).map_err(status)?;
            if n == 0 { break; }
            total = total.checked_add(1).ok_or(Error::TooLarge)?;
            visit(&row, total - 1)?;
        }
        Ok(total)
    })();
    let _ = unsafe { platform::fs_close(fd) };
    result
}

#[cfg(any(chaos_scoped_files, chaos_surface_services))]
fn list_files(path: &[u8], offset: u32, limit: u8, out: &mut [u8]) -> Result<usize, Error> {
    let relative = relative(path)?;
    let total = scan_directory(relative, |_, _| Ok(()))?;
    if offset > u16::MAX as u32 || offset > u32::from(total) {
        return Err(Error::Bad);
    }
    if out.len() < 6 { return Err(Error::Io); }
    out[..2].copy_from_slice(&total.to_le_bytes());
    out[2..4].copy_from_slice(&(offset as u16).to_le_bytes());
    let mut count = 0u16;
    let mut cursor = 6usize;
    scan_directory(relative, |entry, seen| {
        if u32::from(seen) < offset || count >= u16::from(limit) { return Ok(()); }
        let name = entry.name_bytes().ok_or(Error::Io)?;
        let size = entry_size(relative, entry)?;
        if name.len() > 255 || cursor + 1 + name.len() + 9 > out.len() { return Err(Error::TooLarge); }
        out[cursor] = name.len() as u8;
        cursor += 1;
        out[cursor..cursor + name.len()].copy_from_slice(name);
        cursor += name.len();
        out[cursor] = u8::from(entry.kind == ENTRY_DIRECTORY);
        cursor += 1;
        out[cursor..cursor + 4].copy_from_slice(&size.to_le_bytes());
        cursor += 4;
        out[cursor..cursor + 4].fill(0);
        cursor += 4;
        count += 1;
        Ok(())
    })?;
    out[4..6].copy_from_slice(&count.to_le_bytes());
    Ok(cursor)
}

#[cfg(any(chaos_scoped_files, chaos_surface_services))]
fn stat_file(path: &[u8]) -> Result<(bool, u32, u32), Error> {
    let relative = relative(path)?;
    if let Ok((fd, _, _)) = crate::platform::directory::open_data_directory_status(relative, true) {
        let result = unsafe { platform::fs_close(fd) } == 0;
        return result.then_some((true, 0, 0)).ok_or(Error::Io);
    }
    let file = crate::platform::directory::open_data_file(relative, READ).map_err(status)?;
    let size = u32::try_from(file.seek(0, 2).map_err(status)?).map_err(|_| Error::TooLarge)?;
    Ok((false, size, 0))
}

#[cfg(any(chaos_scoped_files, chaos_surface_services))]
fn remove_file(path: &[u8], directory: bool) -> Result<(), Error> {
    let relative = relative(path)?;
    if !write_allowed(relative) { return Err(Error::Access); }
    let absolute = crate::platform::directory::data_file_path(relative).map_err(status)?;
    if directory {
        let (fd, _, _) = crate::platform::directory::open_data_directory_status(relative, true).map_err(status)?;
        if unsafe { platform::fs_close(fd) } != 0 { return Err(Error::Io); }
    } else {
        let _ = crate::platform::directory::open_data_file(relative, READ).map_err(status)?;
    }
    let function = if directory { crate::generated_symbols::SYMBOLS.nuttx_rmdir } else { crate::generated_symbols::SYMBOLS.nuttx_unlink };
    let call: unsafe extern "C" fn(*const u8) -> i32 = unsafe { mem::transmute(function) };
    let result = unsafe { call(absolute.as_ptr()) };
    if result == 0 { Ok(()) } else { Err(status(result)) }
}

#[cfg(any(chaos_scoped_files, chaos_surface_services))]
fn mkdir_file(path: &[u8]) -> Result<(), Error> {
    let relative = relative(path)?;
    if !write_allowed(relative) { return Err(Error::Access); }
    let absolute = crate::platform::directory::data_file_path(relative).map_err(status)?;
    let call: unsafe extern "C" fn(*const u8, u32) -> i32 = unsafe { mem::transmute(crate::generated_symbols::SYMBOLS.nuttx_mkdir) };
    let result = unsafe { call(absolute.as_ptr(), 0o700) };
    if result == 0 { Ok(()) } else { Err(status(result)) }
}

#[cfg(any(chaos_scoped_files, chaos_surface_services))]
fn rename_file(from: &[u8], to: &[u8]) -> Result<(), Error> {
    let from = relative(from)?;
    let to = relative(to)?;
    if !write_allowed(from) || !write_allowed(to) { return Err(Error::Access); }
    let from = crate::platform::directory::data_file_path(from).map_err(status)?;
    let to = crate::platform::directory::data_file_path(to).map_err(status)?;
    if rename_path(&from, &to) { Ok(()) } else { Err(Error::Io) }
}

#[cfg(any(chaos_scoped_files, chaos_surface_services))]
fn copy_file(from: &[u8], to: &[u8], overwrite: bool) -> Result<(), Error> {
    let from = relative(from)?;
    let to = relative(to)?;
    if !write_allowed(to) { return Err(Error::Access); }
    if !overwrite && crate::platform::directory::open_data_file(to, READ).is_ok() { return Err(Error::Exists); }
    let source = crate::platform::directory::open_data_file(from, READ).map_err(status)?;
    let destination = crate::platform::directory::data_file_path(to).map_err(status)?;
    let dest = crate::platform::p67_storage::File::open(&destination, WRITE).map_err(status)?;
    let mut buffer = [0u8; 512];
    loop {
        let n = unsafe { platform::fs_read(source.0, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
        if n == 0 { break; }
        if n < 0 || !unsafe { io::fs_write_all(dest.0, &buffer[..n as usize]) } { return Err(Error::Io); }
    }
    Ok(())
}
