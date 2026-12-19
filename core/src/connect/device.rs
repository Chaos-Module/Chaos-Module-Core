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

#[cfg(chaos_application_service)]
#[path = "media.rs"]
mod media;

const STAGE: &[u8] = b"/data/chaos/cube-connect.upload\0";
const READ: i32 = platform::O_RDONLY | FS_O_NOFOLLOW;
const WRITE: i32 = platform::O_WRONLY | platform::O_CREAT | platform::O_TRUNC | FS_O_NOFOLLOW;
const SNAPSHOT_LIMIT: usize = 8192;

pub(crate) struct DeviceMailboxes {
    snapshot: [u8; SNAPSHOT_LIMIT + 1],
    length: usize,
}

impl DeviceMailboxes {
    /// Plain constructor for carriers that build their own session.
    pub(crate) const fn new() -> Self {
        Self {
            snapshot: [0; SNAPSHOT_LIMIT + 1],
            length: 0,
        }
    }

    // One authenticated connection owns STAGE and this snapshot. The carrier
    // allocates the session off the stack of the firmware Bluetooth callback.
    #[cfg(all(not(chaos_lvgl8), chaos_target_generated))]
    pub(crate) const fn carrier() -> Carrier<'static, Self> {
        Carrier::new(
            Self {
                snapshot: [0; SNAPSHOT_LIMIT + 1],
                length: 0,
            },
            &connect_module,
        )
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

impl Mailboxes for DeviceMailboxes {
    #[cfg(chaos_application_service)]
    type Reader = Option<media::Reader>;
    #[cfg(not(chaos_application_service))]
    type Reader = ();
    type Stage = Option<i32>;

    #[cfg(chaos_application_service)]
    const MEDIA: bool = true;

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
        Ok((Some(reader), length))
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
        Ok((Self::Reader::default(), self.length as u32))
    }

    fn read(
        &mut self,
        _reader: &mut Self::Reader,
        offset: u32,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        #[cfg(chaos_application_service)]
        if let Some(reader) = _reader {
            return reader.read(offset, out);
        }
        let start = offset as usize;
        let bytes = self.snapshot.get(start..self.length).ok_or(Error::Bad)?;
        let count = bytes.len().min(out.len());
        out[..count].copy_from_slice(&bytes[..count]);
        Ok(count)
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
