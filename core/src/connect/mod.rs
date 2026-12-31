//! ChaosConnect session and bounded routing for the Cube intake worker.
//!
//! A carrier owns one instance, feeds authenticated serial bytes, and closes
//! the instance when its peer disconnects. Approval is a local UI decision.

#[cfg(feature = "cube-intake")]
pub(crate) mod device;
#[cfg(chaos_application_service)]
mod delivery;
/// N67 rides the system L2 transport; it never opens its own SPP socket.
#[cfg(chaos_lvgl8)]
pub(crate) mod n67;
#[cfg(all(feature = "cube-intake", not(chaos_lvgl8), chaos_target_generated))]
pub(crate) mod p67;
#[cfg(all(feature = "cube-intake", chaos_connect_plugin))]
pub(crate) mod plugin;
#[cfg(all(feature = "cube-intake", chaos_connect_plugin, chaos_lvgl8))]
pub(crate) use n67 as transport;
#[cfg(all(feature = "cube-intake", chaos_connect_plugin, not(chaos_lvgl8)))]
pub(crate) use p67 as transport;
pub(crate) mod serial;
mod wire;

use wire::{crc_update, Request, Stream, CHUNK, CRC_START, MAX_PAYLOAD, MAX_RECORD};

const READ: u32 = 1;
const WRITE: u32 = 2;
const RENAME: u32 = 4;
const MEDIA_READ: u32 = 64;
const NSH: u32 = 32;
const FILE_READ: u32 = 128;
const FILE_WRITE: u32 = 256;
const FILE_CHANGE: u32 = 512;
const INSTALL: u32 = 1024;

// UI selections are separate from legacy wire bits. In particular, Cube
// staging rights must never grant ordinary file writes (or vice versa).
pub(crate) mod grants {
    pub const CUBES: u8 = 1;
    pub const CAPTURES: u8 = 2;
    pub const BROWSE: u8 = 4;
    pub const UPLOAD: u8 = 8;
    pub const CHANGE: u8 = 16;
    pub const THEMES: u8 = 32;
    pub const TERMINAL: u8 = 64;
    pub const ENABLED: u8 = CUBES | CAPTURES | BROWSE | UPLOAD | CHANGE | THEMES | TERMINAL;
    pub(super) fn mask(selected: u8) -> u32 {
        use super::*;
        let mut mask = if selected == 0 { 0 } else { READ };
        for (bit, rights) in [
            (CUBES, WRITE | RENAME),
            (CAPTURES, MEDIA_READ),
            (BROWSE, FILE_READ),
            (UPLOAD, FILE_READ | FILE_WRITE),
            (CHANGE, FILE_READ | FILE_CHANGE),
            (THEMES, INSTALL),
            (TERMINAL, NSH),
        ] {
            if selected & bit != 0 {
                mask |= rights
            }
        }
        mask
    }
}
const ASK: u8 = 2;
const APPROVAL_MS: u64 = 60_000;
const IDLE_MS: u64 = 15_000;

mod error;
pub(crate) use error::Error;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Mailbox {
    Catalog,
    StatusSnapshot,
    StatusRequest,
    StatusReply,
    Incoming(usize),
    Load(usize),
    Stop(usize),
    Result(usize),
}

pub(crate) struct Module {
    pub id: &'static [u8],
    pub length: u32,
}

/// The backend maps only these logical mailboxes to existing Core paths.
/// A staged upload uses a backend-owned private location. Each operation
/// keeps the stage available for discard on error. Publish consumes it on
/// success and refuses to replace a live request.
pub(crate) trait Mailboxes {
    type Reader;
    type Stage;

    // Optional virtual tree. Neither a read grant nor a Cube upload grant
    // authorizes browsing. Carriers without an isolated backend stay closed.
    const MEDIA: bool = false;
    const FILES: bool = false;
    const TERMINAL: bool = false;
    const DELIVERY: bool = false;
    const SELECTABLE: u8 = 0;
    fn revoke_services(&mut self) {}
    fn nsh_open(&mut self) -> Result<(u32, u8, i32), Error> {
        Err(Error::Access)
    }
    fn nsh_write(&mut self, _: u32, _: &[u8]) -> Result<(), Error> {
        Err(Error::Access)
    }
    fn nsh_read(&mut self, _: u32, _: &mut [u8]) -> Result<(u8, i32, usize), Error> {
        Err(Error::Access)
    }
    fn nsh_close(&mut self, _: u32) -> Result<(), Error> {
        Err(Error::Access)
    }
    #[cfg(chaos_application_service)]
    fn delivery_begin(&mut self, _: &[u8]) -> Result<(u32, u8, u32, u32), Error> {
        Err(Error::Access)
    }
    #[cfg(chaos_application_service)]
    fn delivery_status(&mut self, _: u32) -> Result<(u32, u8, u32, u32), Error> {
        Err(Error::Access)
    }
    #[cfg(chaos_application_service)]
    fn delivery_open_file(&mut self, _: u32, _: &[u8]) -> Result<(u32, u8, u32, u32), Error> {
        Err(Error::Access)
    }
    #[cfg(chaos_application_service)]
    fn delivery_write(&mut self, _: u32, _: &[u8]) -> Result<(u32, u8, u32, u32), Error> {
        Err(Error::Access)
    }
    #[cfg(chaos_application_service)]
    fn delivery_end_file(&mut self, _: u32) -> Result<(u32, u8, u32, u32), Error> {
        Err(Error::Access)
    }
    #[cfg(chaos_application_service)]
    fn delivery_commit(&mut self, _: u32) -> Result<(u32, u8, u32, u32), Error> {
        Err(Error::Access)
    }
    #[cfg(chaos_application_service)]
    fn delivery_abort(&mut self, _: u32) -> Result<(u32, u8, u32, u32), Error> {
        Err(Error::Access)
    }
    fn list_media(&mut self, _: &[u8], _: u32, _: u8, _: &mut [u8]) -> Result<usize, Error> {
        Err(Error::Access)
    }
    fn stat_media(&mut self, _: &[u8]) -> Result<(bool, u32), Error> {
        Err(Error::Access)
    }
    fn open_media(&mut self, _: &[u8]) -> Result<(Self::Reader, u32), Error> {
        Err(Error::Access)
    }
    fn list_files(&mut self, _: &[u8], _: u32, _: u8, _: &mut [u8]) -> Result<usize, Error> {
        Err(Error::Access)
    }
    fn stat_file(&mut self, _: &[u8]) -> Result<(bool, u32, u32), Error> {
        Err(Error::Access)
    }
    fn open_file(&mut self, _: &[u8]) -> Result<(Self::Reader, u32), Error> {
        Err(Error::Access)
    }
    fn remove_file(&mut self, _: &[u8], _: bool) -> Result<(), Error> {
        Err(Error::Access)
    }
    fn mkdir_file(&mut self, _: &[u8]) -> Result<(), Error> {
        Err(Error::Access)
    }
    fn rename_file(&mut self, _: &[u8], _: &[u8]) -> Result<(), Error> {
        Err(Error::Access)
    }
    fn copy_file(&mut self, _: &[u8], _: &[u8], _: bool) -> Result<(), Error> {
        Err(Error::Access)
    }
    fn stage_file(&mut self, _: &[u8], _: u32, _: bool) -> Result<Self::Stage, Error> {
        Err(Error::Access)
    }
    fn publish_file(&mut self, _: &mut Self::Stage, _: &[u8]) -> Result<(), Error> {
        Err(Error::Access)
    }
    fn size(&mut self, path: Mailbox) -> Result<u32, Error>;
    fn open(&mut self, path: Mailbox) -> Result<(Self::Reader, u32), Error>;
    fn read(
        &mut self,
        reader: &mut Self::Reader,
        offset: u32,
        out: &mut [u8],
    ) -> Result<usize, Error>;
    fn close(&mut self, reader: Self::Reader);
    fn stage(&mut self) -> Result<Self::Stage, Error>;
    fn append(&mut self, stage: &mut Self::Stage, bytes: &[u8]) -> Result<(), Error>;
    fn publish(&mut self, stage: &mut Self::Stage, destination: Mailbox) -> Result<(), Error>;
    fn discard(&mut self, stage: Self::Stage);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct UploadName {
    destination: Mailbox,
    suffix: [u8; 16],
}

struct Upload<S> {
    stage: S,
    name: UploadName,
    progress_ms: u32,
    expected: u32,
    written: u32,
    crc: u32,
    committed: bool,
}

struct FileUpload<S> {
    stage: S,
    path: [u8; 255],
    path_len: usize,
    expected: u32,
    written: u32,
    crc: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Authorization {
    NoRequest,
    Pending,
    Allowed,
    Denied,
    Expired,
}

struct State<'a, F: Mailboxes> {
    files: F,
    modules: &'a dyn Fn(usize) -> Option<Module>,
    reader: Option<F::Reader>,
    upload: Option<Upload<F::Stage>>,
    file_upload: Option<FileUpload<F::Stage>>,
    epoch: u32,
    prefix: Option<u16>,
    auth: Authorization,
    mask: u32,
    approval_deadline: u64,
    idle_deadline: u64,
    closed: bool,
}

pub(crate) struct Session<'a, F: Mailboxes> {
    state: State<'a, F>,
    stream: Stream,
    response: [u8; MAX_RECORD],
    payload: [u8; MAX_PAYLOAD],
}

impl<'a, F: Mailboxes> Session<'a, F> {
    /// The carrier supplies a nonzero epoch unique across its connections.
    pub(crate) const fn new(
        files: F,
        modules: &'a dyn Fn(usize) -> Option<Module>,
        epoch: u32,
    ) -> Self {
        assert!(epoch != 0);
        Self {
            state: State {
                files,
                modules,
                epoch,
                reader: None,
                upload: None,
                file_upload: None,
                prefix: None,
                auth: Authorization::NoRequest,
                mask: 0,
                approval_deadline: 0,
                idle_deadline: 0,
                closed: false,
            },
            stream: Stream::new(),
            response: [0; MAX_RECORD],
            payload: [0; MAX_PAYLOAD],
        }
    }

    // Only a validated, unfinished Cube body may extend the display lease.
    // Polls, status mailboxes and other file writes cannot renew it.
    pub(crate) fn cube_progress(&self) -> Option<u32> {
        let upload = self.state.upload.as_ref()?;
        (self.state.auth == Authorization::Allowed
            && self.state.mask & WRITE != 0
            && !upload.committed
            && matches!(upload.name.destination, Mailbox::Incoming(_)))
            .then_some(upload.progress_ms)
    }

    pub(crate) fn pending_approval(&mut self, now_ms: u64) -> Option<u32> {
        self.state.expire(now_ms);
        (self.state.auth == Authorization::Pending).then_some(self.state.epoch)
    }

    pub(crate) fn authorized(&self) -> bool {
        self.state.auth == Authorization::Allowed
    }

    /// Resolve a live prompt from the watch UI. The peer cannot issue this call.
    pub(crate) fn decide(&mut self, epoch: u32, permit_upload: Option<bool>, now_ms: u64) -> bool {
        if self.pending_approval(now_ms) != Some(epoch) {
            return false;
        }
        self.state.auth = if permit_upload.is_some() {
            Authorization::Allowed
        } else {
            Authorization::Denied
        };
        self.state.mask = match permit_upload {
            Some(true) => READ | WRITE | RENAME,
            Some(false) => READ,
            None => 0,
        };
        self.state.idle_deadline = now_ms.saturating_add(IDLE_MS);
        true
    }

    /// Only the local UI may create or replace a grant. Old handles must
    /// not survive a downgrade or be reused after a new phone connects.
    pub(crate) fn set_grants(&mut self, epoch: u32, choices: Option<u8>, now: u64) -> bool {
        self.state.expire(now);
        let state = &mut self.state;
        if F::SELECTABLE == 0
            || state.closed
            || state.epoch != epoch
            || !(matches!(state.auth, Authorization::Pending | Authorization::Allowed)
                || (state.auth == Authorization::Denied && state.approval_deadline > now))
            || choices.is_some_and(|v| v & !F::SELECTABLE != 0)
        {
            return false;
        }
        let next = choices.map_or(0, grants::mask);
        if state.mask & !next != 0 {
            state.close_reader();
            state.abort();
            state.files.revoke_services();
        }
        state.mask = next;
        state.auth = if choices.is_some_and(|value| value != 0) {
            Authorization::Allowed
        } else {
            Authorization::Denied
        };
        state.idle_deadline = now.saturating_add(IDLE_MS);
        if choices.is_none() {
            state.approval_deadline = now;
        }
        true
    }

    pub(crate) fn decide_media(&mut self, epoch: u32, now_ms: u64) -> bool {
        if !F::MEDIA || !self.decide(epoch, Some(false), now_ms) {
            return false;
        }
        self.state.mask |= MEDIA_READ;
        true
    }

    #[cfg(test)]
    pub(crate) fn receive(
        &mut self,
        now_ms: u64,
        bytes: &[u8],
        mut send: impl FnMut(&[u8]),
    ) -> bool {
        self.state.expire(now_ms);
        if self.state.closed {
            return false;
        }
        let Self {
            state,
            stream,
            response,
            payload,
        } = self;
        let framed = stream.feed(bytes, |packet| {
            if let Some(size) = state.reply(packet, now_ms, payload, response) {
                send(&response[..size]);
            }
        });
        if !framed || state.closed {
            self.disconnect();
            return false;
        }
        true
    }

    /// Frame-oriented attach for carriers that deliver whole envelopes.
    ///
    /// The transport owns authentication; the session only needs a fresh epoch
    /// and cleared approval state per connection.
    pub(crate) fn attach(&mut self, epoch: u32) {
        assert_ne!(epoch, 0);
        self.disconnect();
        let state = &mut self.state;
        state.epoch = epoch;
        state.prefix = None;
        state.auth = Authorization::NoRequest;
        state.mask = 0;
        state.reader = None;
        state.upload = None;
        state.file_upload = None;
        state.approval_deadline = 0;
        state.idle_deadline = 0;
        state.closed = false;
    }

    /// Handle one complete WearPacket envelope and emit at most one reply.
    ///
    /// Frame carriers never see partial records, so this skips the stream
    /// reassembly that `serial::Carrier` needs.
    pub(crate) fn receive_frame(
        &mut self,
        now_ms: u64,
        packet: &[u8],
        mut send: impl FnMut(&[u8]),
    ) -> bool {
        self.state.expire(now_ms);
        if self.state.closed {
            self.disconnect();
            return false;
        }
        let (reply, closed) = {
            let Self {
                state,
                response,
                payload,
                ..
            } = self;
            let reply = state.reply(packet, now_ms, payload, response);
            (reply, state.closed)
        };
        if let Some(size) = reply {
            // A SAR frame already has a length. Only the serial carrier uses the u32 prefix.
            send(&self.response[4..size]);
        }
        if closed {
            self.disconnect();
            return false;
        }
        true
    }

    pub(crate) fn disconnect(&mut self) {
        self.state.close();
        self.stream.reset();
    }
}

impl<F: Mailboxes> Drop for Session<'_, F> {
    fn drop(&mut self) {
        self.disconnect();
    }
}

impl<F: Mailboxes> State<'_, F> {
    fn reply(
        &mut self,
        packet: &[u8],
        now_ms: u64,
        payload: &mut [u8; MAX_PAYLOAD],
        response: &mut [u8; MAX_RECORD],
    ) -> Option<usize> {
        if self.closed {
            return None;
        }
        let request = Request::decode(packet)?;
        let (status, answer) = match self.dispatch(&request, now_ms, payload) {
            Ok(size) => (0, &payload[..size]),
            Err(error) => (error as u8, &payload[..0]),
        };
        request.encode_reply(status, answer, response)
    }

    fn close(&mut self) {
        self.close_reader();
        self.abort();
        self.files.revoke_services();
        self.closed = true;
        self.auth = Authorization::NoRequest;
        self.mask = 0;
    }

    fn expire(&mut self, now_ms: u64) {
        if self.auth == Authorization::Pending && now_ms >= self.approval_deadline {
            self.auth = Authorization::Expired;
        } else if self.auth == Authorization::Allowed && now_ms >= self.idle_deadline {
            self.close();
        }
    }

    fn close_reader(&mut self) {
        if let Some(reader) = self.reader.take() {
            self.files.close(reader);
        }
    }

    fn abort(&mut self) {
        if let Some(upload) = self.upload.take() {
            self.files.discard(upload.stage);
        }
        if let Some(upload) = self.file_upload.take() {
            self.files.discard(upload.stage);
        }
    }

    fn dispatch(
        &mut self,
        request: &Request<'_>,
        now_ms: u64,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        let data = request.payload;
        let prefix = (request.id >> 16) as u16;
        if request.op == 1 {
            if data != b"CCA1" {
                return Err(Error::Unsupported);
            }
            match self.prefix {
                Some(current) if current != prefix => return Err(Error::Sequence),
                Some(_) => (),
                None => {
                    self.prefix = Some(prefix);
                    self.auth = Authorization::Pending;
                    self.approval_deadline = now_ms.saturating_add(APPROVAL_MS);
                }
            }
            // Keep the original eleven bytes for older hosts. SPP can queue
            // four ordered chunks, with only one file handle and reply buffer.
            if F::MEDIA {
                out[..11].copy_from_slice(&[1, 0, 8, 0x10, 0, 254, 0, 4, 0, 0, 0]);
                out[11..16].copy_from_slice(b"CUBE\x01");
                if F::SELECTABLE != 0 {
                    out[15] |= 0x10; // in-session permissions
                    if F::SELECTABLE & grants::BROWSE != 0 {
                        out[15] |= 2;
                        out[3] |= 2;
                    }
                    if F::SELECTABLE & grants::TERMINAL != 0 {
                        out[15] |= 4;
                    }
                    if F::SELECTABLE & grants::THEMES != 0 {
                        out[15] |= 8;
                        out[3] |= 0x20;
                    }
                }
                return Ok(16);
            }
            out[..11].copy_from_slice(&[1, 0, 8, 0, 0, 254, 0, 1, 0, 0, 0]);
            return Ok(11);
        }
        if self.prefix != Some(prefix) {
            return Err(Error::Access);
        }
        self.idle_deadline = now_ms.saturating_add(IDLE_MS);
        match request.op {
            0x30 => {
                require_empty(data)?;
                out[..4].copy_from_slice(&[1, 0, ASK, self.auth as u8]);
                out[4..8].copy_from_slice(&self.epoch.to_le_bytes());
                return Ok(8);
            }
            0x42 => {
                require_empty(data)?;
                out[..4].copy_from_slice(&[1, 1, ASK, self.auth as u8]);
                out[4..8].copy_from_slice(&self.mask.to_le_bytes());
                out[8..12].copy_from_slice(&self.epoch.to_le_bytes());
                out[12] = u8::from(self.auth == Authorization::Allowed);
                return Ok(13);
            }
            0x43 => {
                require_empty(data)?;
                self.close();
                return Ok(0);
            }
            _ => (),
        }
        if self.auth != Authorization::Allowed {
            return Err(Error::Access);
        }
        match request.op {
            0x02 => {
                let (path, rest) = read_path(data)?;
                let [a, b, c, d, limit @ 1..=16] = rest else {
                    return Err(Error::Bad);
                };
                let offset = u32::from_le_bytes([*a, *b, *c, *d]);
                if offset > u16::MAX as u32 {
                    return Err(Error::Bad);
                }
                let size = if self.mask & FILE_READ != 0 && F::FILES {
                    self.files.list_files(path, offset, *limit, out)?
                } else if self.mask & MEDIA_READ != 0 {
                    self.files.list_media(path, offset, *limit, out)?
                } else {
                    return Err(Error::Access);
                };
                if !(6..=out.len()).contains(&size) {
                    return Err(Error::Io);
                }
                Ok(size)
            }
            0x03 if self.mask & READ != 0 => {
                let (path, rest) = read_path(data)?;
                require_empty(rest)?;
                let (directory, size) = match self.mailbox(path) {
                    Ok(mailbox) => (false, self.files.size(mailbox)?),
                    Err(Error::Access) if self.mask & FILE_READ != 0 && F::FILES => {
                        self.files.stat_file(path).map(|(dir, size, _)| (dir, size))?
                    }
                    Err(Error::Access) if self.mask & MEDIA_READ != 0 => {
                        self.files.stat_media(path)?
                    }
                    Err(error) => return Err(error),
                };
                out[..9].fill(0);
                out[0] = u8::from(directory);
                out[1..5].copy_from_slice(&size.to_le_bytes());
                Ok(9)
            }
            0x04 if self.mask & FILE_WRITE != 0 && F::FILES => {
                let (path, tail) = read_path(data)?;
                require_empty(tail)?;
                if cube_path(path) {
                    return Err(Error::Access);
                }
                self.files.mkdir_file(path).map(|()| 0)
            }
            0x05 if self.mask & (RENAME | FILE_CHANGE) != 0 => {
                let (path, tail) = read_path(data)?;
                require_empty(tail)?;
                if self.mask & FILE_CHANGE != 0 && F::FILES && !cube_path(path) {
                    return self.files.remove_file(path, false).map(|()| 0);
                }
                if self.mask & RENAME == 0 {
                    return Err(Error::Access);
                }
                let name = self.upload_name(path)?;
                if self
                    .upload
                    .as_ref()
                    .is_none_or(|upload| upload.name != name)
                {
                    return Err(Error::NotFound);
                }
                self.abort();
                Ok(0)
            }
            0x06 if self.mask & FILE_CHANGE != 0 && F::FILES => {
                let (path, tail) = read_path(data)?;
                require_empty(tail)?;
                if cube_path(path) {
                    return Err(Error::Access);
                }
                self.files.remove_file(path, true).map(|()| 0)
            }
            0x07 if self.mask & (RENAME | FILE_CHANGE) != 0 => {
                let (from, rest) = read_path(data)?;
                let (to, tail) = read_path(rest)?;
                require_empty(tail)?;
                if self.mask & FILE_CHANGE != 0 && F::FILES && !cube_path(from) && !cube_path(to) {
                    return self.files.rename_file(from, to).map(|()| 0);
                }
                if self.mask & RENAME == 0 {
                    return Err(Error::Access);
                }
                let name = self.upload_name(from)?;
                let destination = self.exact_mailbox(rest)?;
                if name.destination != destination {
                    return Err(Error::Access);
                }
                let upload = self.upload.as_mut().ok_or(Error::NotFound)?;
                if upload.name != name || !upload.committed {
                    return Err(Error::Sequence);
                }
                self.files.publish(&mut upload.stage, destination)?;
                self.upload = None;
                Ok(0)
            }
            0x08 if self.mask & FILE_CHANGE != 0 && F::FILES => {
                let (from, rest) = read_path(data)?;
                let (to, tail) = read_path(rest)?;
                let [overwrite] = tail else { return Err(Error::Bad); };
                if cube_path(to) {
                    return Err(Error::Access);
                }
                self.files.copy_file(from, to, *overwrite != 0).map(|()| 0)
            }
            0x10 if self.mask & READ != 0 => {
                if self.reader.is_some() {
                    return Err(Error::Busy);
                }
                let (path, rest) = read_path(data)?;
                require_empty(rest)?;
                let (reader, length) = match self.mailbox(path) {
                    Ok(
                        mailbox @ (Mailbox::Catalog
                        | Mailbox::StatusSnapshot
                        | Mailbox::StatusReply
                        | Mailbox::Result(_)),
                    ) => self.files.open(mailbox)?,
                    Err(Error::Access) if self.mask & FILE_READ != 0 && F::FILES => {
                        self.files.open_file(path)?
                    }
                    Err(Error::Access) if self.mask & MEDIA_READ != 0 => {
                        self.files.open_media(path)?
                    }
                    _ => return Err(Error::Access),
                };
                self.reader = Some(reader);
                out[..4].copy_from_slice(&length.to_le_bytes());
                Ok(4)
            }
            0x11 if self.mask & READ != 0 => {
                let [a, b, c, d, low, high] = data else {
                    return Err(Error::Bad);
                };
                let count = u16::from_le_bytes([*low, *high]) as usize;
                if !(1..=CHUNK).contains(&count) {
                    return Err(Error::Bad);
                }
                let reader = self.reader.as_mut().ok_or(Error::Sequence)?;
                let size = self.files.read(
                    reader,
                    u32::from_le_bytes([*a, *b, *c, *d]),
                    &mut out[..count],
                )?;
                if size > count {
                    return Err(Error::Io);
                }
                Ok(size)
            }
            0x12 if self.mask & READ != 0 => {
                require_empty(data)?;
                self.close_reader();
                Ok(0)
            }
            0x20 if self.mask & WRITE != 0 => self.start_upload(data, now_ms),
            0x20 if self.mask & FILE_WRITE != 0 && F::FILES => self.start_file_upload(data),
            0x21 if self.file_upload.is_some() => self.write_file(data),
            0x21 if self.mask & WRITE != 0 => self.write(data, now_ms),
            0x22 if self.file_upload.is_some() => self.commit_file(data),
            0x22 if self.mask & WRITE != 0 => self.commit(data),
            0x23 if self.mask & WRITE != 0 => {
                require_empty(data)?;
                self.abort();
                Ok(0)
            }
            0x23 if self.file_upload.is_some() && self.mask & FILE_WRITE != 0 => {
                require_empty(data)?;
                self.abort();
                Ok(0)
            }
            0x31 => {
                out[..data.len()].copy_from_slice(data);
                Ok(data.len())
            }
            0x50 if self.mask & NSH != 0 && F::TERMINAL => {
                require_empty(data)?;
                let (lease, state, error) = self.files.nsh_open()?;
                out[..4].copy_from_slice(&lease.to_le_bytes());
                out[4] = state;
                out[5..9].copy_from_slice(&error.to_le_bytes());
                Ok(9)
            }
            0x51 if self.mask & NSH != 0 && F::TERMINAL => {
                let (lease, bytes) = data.split_at_checked(4).ok_or(Error::Bad)?;
                let lease = u32::from_le_bytes(lease.try_into().unwrap());
                if bytes.is_empty() || bytes.len() > CHUNK {
                    return Err(Error::Bad);
                }
                self.files.nsh_write(lease, bytes)?;
                Ok(0)
            }
            0x52 if self.mask & NSH != 0 && F::TERMINAL => {
                let [a, b, c, d, low, high] = data else {
                    return Err(Error::Bad);
                };
                let lease = u32::from_le_bytes([*a, *b, *c, *d]);
                let capacity = u16::from_le_bytes([*low, *high]) as usize;
                if !(1..=CHUNK).contains(&capacity) || 9 + capacity > out.len() {
                    return Err(Error::Bad);
                }
                let (state, error, size) = self.files.nsh_read(lease, &mut out[9..9 + capacity])?;
                if size > capacity {
                    return Err(Error::Io);
                }
                out[..4].copy_from_slice(&lease.to_le_bytes());
                out[4] = state;
                out[5..9].copy_from_slice(&error.to_le_bytes());
                Ok(9 + size)
            }
            0x53 if self.mask & NSH != 0 && F::TERMINAL => {
                let [a, b, c, d] = data else {
                    return Err(Error::Bad);
                };
                self.files.nsh_close(u32::from_le_bytes([*a, *b, *c, *d]))?;
                Ok(0)
            }
            #[cfg(chaos_application_service)]
            0x60 if self.mask & INSTALL != 0 && F::DELIVERY => {
                ticket(out, self.files.delivery_begin(data)?)
            }
            #[cfg(chaos_application_service)]
            0x61 if self.mask & INSTALL != 0 && F::DELIVERY => {
                let token = delivery_token(data)?;
                ticket(out, self.files.delivery_status(token)?)
            }
            #[cfg(chaos_application_service)]
            0x62 if self.mask & INSTALL != 0 && F::DELIVERY => {
                let (token, rest) = delivery_parts(data)?;
                ticket(out, self.files.delivery_open_file(token, rest)?)
            }
            #[cfg(chaos_application_service)]
            0x63 if self.mask & INSTALL != 0 && F::DELIVERY => {
                let (token, rest) = delivery_parts(data)?;
                ticket(out, self.files.delivery_write(token, rest)?)
            }
            #[cfg(chaos_application_service)]
            0x64 if self.mask & INSTALL != 0 && F::DELIVERY => {
                let token = delivery_token(data)?;
                ticket(out, self.files.delivery_end_file(token)?)
            }
            #[cfg(chaos_application_service)]
            0x65 if self.mask & INSTALL != 0 && F::DELIVERY => {
                let token = delivery_token(data)?;
                ticket(out, self.files.delivery_commit(token)?)
            }
            #[cfg(chaos_application_service)]
            0x66 if self.mask & INSTALL != 0 && F::DELIVERY => {
                let token = delivery_token(data)?;
                ticket(out, self.files.delivery_abort(token)?)
            }
            0x41 => {
                require_empty(data)?;
                out[0] = 0;
                Ok(1)
            }
            0x03 | 0x04 | 0x05 | 0x06 | 0x07 | 0x08 | 0x10..=0x12 | 0x20..=0x23 => Err(Error::Access),
            _ => Err(Error::Unsupported),
        }
    }

    fn start_upload(&mut self, data: &[u8], now_ms: u64) -> Result<usize, Error> {
        if self.upload.is_some() || self.file_upload.is_some() {
            return Err(Error::Busy);
        }
        let (path, trailer) = read_path(data)?;
        if self.mask & FILE_WRITE != 0 && F::FILES && !cube_path(path) {
            return self.start_file_upload(data);
        }
        let [a, b, c, d, overwrite] = trailer else {
            return Err(Error::Bad);
        };
        if *overwrite != 0 {
            return Err(Error::Access);
        }
        let name = self.upload_name(path)?;
        let expected = u32::from_le_bytes([*a, *b, *c, *d]);
        let length = match name.destination {
            Mailbox::Incoming(slot) => (self.modules)(slot).ok_or(Error::Access)?.length,
            _ => 17,
        };
        if expected != length {
            return Err(Error::TooLarge);
        }
        let stage = self.files.stage()?;
        self.upload = Some(Upload {
            progress_ms: now_ms as u32,
            stage,
            name,
            expected,
            written: 0,
            crc: CRC_START,
            committed: false,
        });
        Ok(0)
    }

    fn start_file_upload(&mut self, data: &[u8]) -> Result<usize, Error> {
        if self.upload.is_some() || self.file_upload.is_some() {
            return Err(Error::Busy);
        }
        let (path, trailer) = read_path(data)?;
        let [a, b, c, d, overwrite] = trailer else {
            return Err(Error::Bad);
        };
        if cube_path(path) {
            return Err(Error::Access);
        }
        if path.len() > 255 {
            return Err(Error::TooLarge);
        }
        let expected = u32::from_le_bytes([*a, *b, *c, *d]);
        let stage = self
            .files
            .stage_file(path, expected, *overwrite != 0)?;
        let mut stored = [0; 255];
        stored[..path.len()].copy_from_slice(path);
        self.file_upload = Some(FileUpload {
            stage,
            path: stored,
            path_len: path.len(),
            expected,
            written: 0,
            crc: CRC_START,
        });
        Ok(0)
    }

    fn write_file(&mut self, data: &[u8]) -> Result<usize, Error> {
        let (offset, bytes) = data.split_at_checked(4).ok_or(Error::Bad)?;
        let offset = u32::from_le_bytes(offset.try_into().map_err(|_| Error::Bad)?);
        let upload = self.file_upload.as_mut().ok_or(Error::Sequence)?;
        if offset != upload.written
            || bytes.is_empty()
            || bytes.len() > CHUNK
            || bytes.len() as u32 > upload.expected.saturating_sub(upload.written)
        {
            return Err(Error::Sequence);
        }
        if let Err(error) = self.files.append(&mut upload.stage, bytes) {
            self.abort();
            return Err(error);
        }
        upload.written += bytes.len() as u32;
        upload.crc = crc_update(upload.crc, bytes);
        Ok(0)
    }

    fn commit_file(&mut self, data: &[u8]) -> Result<usize, Error> {
        let checksum = u32::from_le_bytes(data.try_into().map_err(|_| Error::Bad)?);
        let upload = self.file_upload.take().ok_or(Error::Sequence)?;
        let invalid = upload.written != upload.expected || !upload.crc != checksum;
        if invalid {
            self.files.discard(upload.stage);
            self.abort();
            return Err(if upload.written != upload.expected {
                Error::Sequence
            } else {
                Error::Crc
            });
        }
        let path = upload.path;
        let path_len = upload.path_len;
        let mut stage = upload.stage;
        self.files.publish_file(&mut stage, &path[..path_len])?;
        Ok(0)
    }


    fn write(&mut self, data: &[u8], now_ms: u64) -> Result<usize, Error> {
        let (offset, bytes) = data.split_at_checked(4).ok_or(Error::Bad)?;
        let offset = u32::from_le_bytes(offset.try_into().map_err(|_| Error::Bad)?);
        let upload = self.upload.as_mut().ok_or(Error::Sequence)?;
        if upload.committed
            || offset != upload.written
            || bytes.is_empty()
            || bytes.len() > CHUNK
            || bytes.len() as u32 > upload.expected - upload.written
        {
            return Err(Error::Sequence);
        }
        if !matches!(upload.name.destination, Mailbox::Incoming(_)) {
            for (position, &byte) in (offset..).zip(bytes) {
                if (position < 16 && !lower_hex(byte)) || (position == 16 && byte != b'\n') {
                    return Err(Error::Bad);
                }
            }
        }
        if let Err(error) = self.files.append(&mut upload.stage, bytes) {
            self.abort();
            return Err(error);
        }
        upload.written += bytes.len() as u32;
        upload.crc = crc_update(upload.crc, bytes);
        upload.progress_ms = now_ms as u32;
        Ok(0)
    }

    fn commit(&mut self, data: &[u8]) -> Result<usize, Error> {
        let checksum = u32::from_le_bytes(data.try_into().map_err(|_| Error::Bad)?);
        let upload = self.upload.as_mut().ok_or(Error::Sequence)?;
        if upload.written != upload.expected {
            return Err(Error::Sequence);
        }
        if !upload.crc != checksum {
            self.abort();
            return Err(Error::Crc);
        }
        upload.committed = true;
        Ok(0)
    }

    fn exact_mailbox(&self, data: &[u8]) -> Result<Mailbox, Error> {
        let (path, rest) = read_path(data)?;
        require_empty(rest)?;
        self.mailbox(path)
    }

    fn mailbox(&self, path: &[u8]) -> Result<Mailbox, Error> {
        let path = path.strip_prefix(b"/data/chaos/").ok_or(Error::Access)?;
        match path {
            b"cube.catalog" => Ok(Mailbox::Catalog),
            b"cube.status" => Ok(Mailbox::StatusSnapshot),
            b"cube.status.request" => Ok(Mailbox::StatusRequest),
            b"cube.status.reply" => Ok(Mailbox::StatusReply),
            _ => {
                let name = path.strip_prefix(b"cube-").ok_or(Error::Access)?;
                let separator = name
                    .iter()
                    .position(|&byte| byte == b'.')
                    .ok_or(Error::Access)?;
                let slot = (0..64)
                    .map_while(|slot| (self.modules)(slot).map(|module| (slot, module)))
                    .find_map(|(slot, module)| (module.id == &name[..separator]).then_some(slot))
                    .ok_or(Error::Access)?;
                match &name[separator..] {
                    b".incoming" => Ok(Mailbox::Incoming(slot)),
                    b".load" => Ok(Mailbox::Load(slot)),
                    b".stop" => Ok(Mailbox::Stop(slot)),
                    b".load.state" => Ok(Mailbox::Result(slot)),
                    _ => Err(Error::Access),
                }
            }
        }
    }

    fn upload_name(&self, path: &[u8]) -> Result<UploadName, Error> {
        let dot = path.len().checked_sub(17).ok_or(Error::Access)?;
        let suffix: [u8; 16] = path[dot + 1..].try_into().map_err(|_| Error::Access)?;
        if path[dot] != b'.' || !suffix.into_iter().all(lower_hex) {
            return Err(Error::Access);
        }
        let destination = self.mailbox(&path[..dot])?;
        match destination {
            Mailbox::Incoming(_) | Mailbox::Load(_) | Mailbox::Stop(_) | Mailbox::StatusRequest => {
                Ok(UploadName {
                    destination,
                    suffix,
                })
            }
            _ => Err(Error::Access),
        }
    }
}

// The phone writes <mailbox>.<nonce> before publishing it. Both names
// belong to the Cube worker, including malformed or unapproved requests.
fn cube_path(path: &[u8]) -> bool {
    path.strip_prefix(b"/data/").is_some_and(cube_relative)
}

fn cube_relative(path: &[u8]) -> bool {
    path.starts_with(b"chaos/cube.") || path.starts_with(b"chaos/cube-")
}

fn lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
}

fn read_path(data: &[u8]) -> Result<(&[u8], &[u8]), Error> {
    let (header, rest) = data.split_at_checked(2).ok_or(Error::Bad)?;
    let count = u16::from_le_bytes([header[0], header[1]]) as usize;
    if !(1..=254).contains(&count) {
        return Err(Error::Bad);
    }
    rest.split_at_checked(count).ok_or(Error::Bad)
}

#[cfg(chaos_application_service)]
fn delivery_token(data: &[u8]) -> Result<u32, Error> {
    let [a, b, c, d] = data else { return Err(Error::Bad); };
    Ok(u32::from_le_bytes([*a, *b, *c, *d]))
}

#[cfg(chaos_application_service)]
fn delivery_parts(data: &[u8]) -> Result<(u32, &[u8]), Error> {
    let (token, rest) = data.split_at_checked(4).ok_or(Error::Bad)?;
    Ok((u32::from_le_bytes(token.try_into().unwrap()), rest))
}

#[cfg(chaos_application_service)]
fn ticket(out: &mut [u8], value: (u32, u8, u32, u32)) -> Result<usize, Error> {
    if out.len() < 13 { return Err(Error::Io); }
    out[..4].copy_from_slice(&value.0.to_le_bytes());
    out[4] = value.1;
    out[5..9].copy_from_slice(&value.2.to_le_bytes());
    out[9..13].copy_from_slice(&value.3.to_le_bytes());
    Ok(13)
}

fn require_empty(data: &[u8]) -> Result<(), Error> {
    if data.is_empty() {
        Ok(())
    } else {
        Err(Error::Bad)
    }
}
