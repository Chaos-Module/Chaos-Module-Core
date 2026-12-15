//! UI-owner only. Keep the codec buffer off the LVGL task's stack.
//! A failed save leaves both the published order and the old file intact.
use super::order::{Order, MAX_BYTES};
use crate::{generated_symbols::FS_O_NOFOLLOW, io, platform};
use core::ptr;
use platform::native_modules as fs;

const PATH: &[u8] = b"/data/chaos/cards.v1\0";
const STAGE: &[u8] = b"/data/chaos/cards.v1.new\0";
static mut BUFFER: [u8; MAX_BYTES] = [0; MAX_BYTES];

unsafe fn read(fd: i32, bytes: &mut [u8]) -> Option<usize> {
    let mut used = 0;
    while used < bytes.len() {
        let count = platform::fs_read(
            fd,
            bytes.as_mut_ptr().add(used).cast(),
            (bytes.len() - used) as u32,
        );
        if count < 0 || count as usize > bytes.len() - used {
            return None;
        }
        if count == 0 {
            break;
        }
        used += count as usize;
    }
    Some(used)
}

unsafe fn eof(fd: i32) -> bool {
    let mut extra = 0u8;
    platform::fs_read(fd, ptr::addr_of_mut!(extra).cast(), 1) == 0
}

pub(super) unsafe fn load(work: &mut Order) -> Result<bool, ()> {
    let fd = platform::fs_open(PATH.as_ptr(), platform::O_RDONLY | FS_O_NOFOLLOW, 0);
    if fd < 0 {
        return if fs::missing_file(fd) {
            Ok(false)
        } else {
            Err(())
        };
    }
    let buf = &mut *ptr::addr_of_mut!(BUFFER);
    let size = read(fd, buf);
    let finished = size.is_some() && eof(fd);
    if platform::fs_close(fd) != 0 || !finished {
        return Err(());
    }
    Ok(work.decode(&buf[..size.ok_or(())?]))
}

unsafe fn verify(bytes: &[u8]) -> bool {
    let fd = platform::fs_open(STAGE.as_ptr(), platform::O_RDONLY | FS_O_NOFOLLOW, 0);
    if fd < 0 {
        return false;
    }
    let mut buf = [0; 128];
    let ok = bytes.chunks(buf.len()).all(|chunk| {
        let part = &mut buf[..chunk.len()];
        read(fd, part) == Some(chunk.len()) && part == chunk
    }) && eof(fd);
    platform::fs_close(fd) == 0 && ok
}

pub(super) unsafe fn save(work: &Order) -> bool {
    if !platform::directory::ensure_directory(b"/data/chaos\0") {
        return false;
    }
    let flags = platform::O_WRONLY | platform::O_CREAT | platform::O_TRUNC | FS_O_NOFOLLOW;
    let fd = platform::fs_open(STAGE.as_ptr(), flags, 0o600);
    if fd < 0 {
        return false;
    }
    let bytes = work.encode(&mut *ptr::addr_of_mut!(BUFFER));
    let written = io::fs_write_all(fd, bytes);
    if platform::fs_close(fd) == 0 && written && verify(bytes) && fs::rename_path(STAGE, PATH) {
        return true;
    }
    fs::unlink_if_present(STAGE);
    false
}
