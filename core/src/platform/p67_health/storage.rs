//! Bounded I/O for existing fitness databases and replaceable UI views.
use super::codec::{INVALID, STALE};
use crate::{
    generated_symbols::{FS_O_NOFOLLOW, SYMBOLS},
    platform::{self, native_modules as fs},
};
use core::{
    mem::transmute,
    ops::{Deref, DerefMut},
    ptr, slice,
};
const IO: i32 = -5;

pub(super) struct Bytes(*mut u8, usize);
impl Bytes {
    pub fn zeroed(n: usize) -> Result<Self, i32> {
        if n == 0 {
            return Ok(Self(ptr::NonNull::<u8>::dangling().as_ptr(), 0));
        }
        if n > super::codec::MAX_VIEW {
            return Err(-27);
        }
        unsafe {
            let alloc: unsafe extern "C" fn(u32, u32) -> *mut u8 = transmute(SYMBOLS.user_memalign);
            let p = alloc(8, n as u32);
            if p.is_null() {
                return Err(-12);
            }
            ptr::write_bytes(p, 0, n);
            Ok(Self(p, n))
        }
    }
}
impl Drop for Bytes {
    fn drop(&mut self) {
        if self.1 != 0 {
            unsafe {
                let free: unsafe extern "C" fn(*mut u8) = transmute(SYMBOLS.user_free);
                free(self.0)
            }
        }
    }
}
impl Deref for Bytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { slice::from_raw_parts(self.0, self.1) }
    }
}
impl DerefMut for Bytes {
    fn deref_mut(&mut self) -> &mut [u8] {
        unsafe { slice::from_raw_parts_mut(self.0, self.1) }
    }
}

struct File(i32);
impl Drop for File {
    fn drop(&mut self) {
        if self.0 >= 0 {
            unsafe {
                platform::fs_close(self.0);
            }
        }
    }
}
impl File {
    fn open(path: &[u8], flags: i32) -> Result<Self, i32> {
        if path.last() != Some(&0) || path[..path.len() - 1].contains(&0) {
            return Err(-22);
        }
        let fd = unsafe { platform::fs_open(path.as_ptr(), flags | FS_O_NOFOLLOW, 0o600) };
        if fd < 0 {
            return Err(if fs::missing_file(fd) { -2 } else { IO });
        }
        Ok(Self(fd))
    }
    fn seek(&self, pos: usize, whence: u32) -> Result<usize, i32> {
        let seek: unsafe extern "C" fn(i32, i64, u32) -> i64 =
            unsafe { transmute(SYMBOLS.capture_lseek) };
        let p = unsafe { seek(self.0, pos as i64, whence) };
        if whence == 0 && p != pos as i64 {
            return Err(IO);
        }
        usize::try_from(p).map_err(|_| IO)
    }
    fn read(&self, mut out: &mut [u8]) -> Result<(), i32> {
        while !out.is_empty() {
            let n = unsafe { platform::fs_read(self.0, out.as_mut_ptr().cast(), out.len() as u32) };
            if n <= 0 || n as usize > out.len() {
                return Err(IO);
            }
            out = &mut out[n as usize..];
        }
        Ok(())
    }
    fn matches(&self, data: &[u8]) -> Result<(), i32> {
        if self.seek(0, 2)? != data.len() {
            return Err(STALE);
        }
        self.seek(0, 0)?;
        let mut buf = [0; 384];
        for chunk in data.chunks(buf.len()) {
            let buf = &mut buf[..chunk.len()];
            self.read(buf)?;
            if chunk != buf {
                return Err(STALE);
            }
        }
        self.eof()
    }
    fn eof(&self) -> Result<(), i32> {
        let mut b = 0u8;
        match unsafe { platform::fs_read(self.0, (&mut b as *mut u8).cast(), 1) } {
            0 => Ok(()),
            1 => Err(STALE),
            _ => Err(IO),
        }
    }
    fn sync_close(mut self) -> Result<(), i32> {
        let sync: unsafe extern "C" fn(i32) -> i32 = unsafe { transmute(SYMBOLS.nuttx_fsync) };
        let flushed = unsafe { sync(self.0) };
        let closed = unsafe { platform::fs_close(self.0) };
        self.0 = -1;
        if flushed != 0 || closed != 0 {
            Err(IO)
        } else {
            Ok(())
        }
    }
}

pub(super) fn load(path: &[u8], limit: usize, optional: bool) -> Result<Bytes, i32> {
    let file = match File::open(path, platform::O_RDONLY) {
        Err(-2) if optional => return Bytes::zeroed(0),
        r => r?,
    };
    let n = file.seek(0, 2)?;
    if n == 0 || n > limit {
        return Err(INVALID);
    }
    let mut bytes = Bytes::zeroed(n)?;
    file.seek(0, 0)?;
    file.read(&mut bytes)?;
    file.eof()?;
    Ok(bytes)
}

pub(super) fn matches(path: &[u8], data: &[u8]) -> Result<(), i32> {
    match File::open(path, platform::O_RDONLY) {
        Err(-2) if data.is_empty() => Ok(()),
        r => r?.matches(data),
    }
}

/// Patch one prevalidated u32 on the existing inode. An incomplete write is
/// repaired only when the observed prefix matches what this call just wrote.
pub(super) fn patch(path: &[u8], original: &mut [u8], off: usize, value: u32) -> Result<(), i32> {
    if off > original.len() || original.len() - off < 4 {
        return Err(INVALID);
    }
    let file = File::open(path, platform::O_RDONLY | platform::O_WRONLY)?;
    file.matches(original)?;
    let mut before = [0; 4];
    before.copy_from_slice(&original[off..off + 4]);
    let next = value.to_le_bytes();
    if before == next {
        return Ok(());
    }
    file.seek(off, 0)?;
    let n = unsafe { platform::fs_write(file.0, next.as_ptr().cast(), 4) };
    let done = file.sync_close();
    if !(1..=4).contains(&n) {
        return Err(IO);
    }
    original[off..off + n as usize].copy_from_slice(&next[..n as usize]);
    if n == 4 && done.is_ok() && matches(path, original).is_ok() {
        return Ok(());
    }
    // The caller includes this attempted write in its reverse rollback pass.
    Err(IO)
}

pub(super) struct View<'a> {
    pub path: &'a [u8],
    pub temp: &'a [u8],
    pub original: &'a [u8],
    pub next: &'a [u8],
}
impl Drop for View<'_> {
    fn drop(&mut self) {
        fs::unlink_if_present(self.temp);
    }
}
impl View<'_> {
    fn stage(&self, data: &[u8]) -> Result<(), i32> {
        let file = File::open(
            self.temp,
            platform::O_WRONLY | platform::O_CREAT | platform::O_TRUNC,
        )?;
        if !unsafe { crate::io::fs_write_all(file.0, data) } {
            return Err(IO);
        }
        file.sync_close()?;
        matches(self.temp, data)
    }
    fn replace(&self, expected: &[u8]) -> Result<(), i32> {
        matches(self.path, expected)?;
        if !fs::rename_path(self.temp, self.path) {
            return Err(IO);
        }
        Ok(())
    }
    fn restore(&self) -> Result<(), i32> {
        if self.original.is_empty() {
            matches(self.path, self.next)?;
            if !fs::unlink_if_present(self.path) {
                return Err(IO);
            }
        } else {
            self.stage(self.original)?;
            self.replace(self.next)?;
        }
        matches(self.path, self.original)
    }
}

/// Both new files must pass a full read-back before either is published.
/// Publish detail first. A mismatched detail is ignored by the native reader.
pub(super) fn pair(
    detail: View<'_>,
    view: View<'_>,
    same_day: impl Fn() -> bool,
) -> Result<(), i32> {
    // A summary-only edit must not rewrite the native timeline. This also
    // handles a valid historical session which has no stage file at all.
    let update_detail = detail.original != detail.next;
    if update_detail {
        detail.stage(detail.next)?;
    }
    view.stage(view.next)?;
    matches(view.path, view.original)?;
    if !same_day() {
        return Err(STALE);
    }
    if update_detail {
        detail.replace(detail.original)?;
    }
    let mut published = false;
    let result = (|| {
        matches(detail.path, detail.next)?;
        if !same_day() {
            return Err(STALE);
        }
        view.replace(view.original)?;
        published = true;
        matches(view.path, view.next)?;
        matches(detail.path, detail.next)?;
        if !same_day() {
            return Err(STALE);
        }
        Ok(())
    })();
    if result.is_err() {
        let a = !published || view.restore().is_ok();
        let b = !update_detail || detail.restore().is_ok();
        if !a || !b {
            return Err(-117);
        }
    }
    result
}

/// V3 keeps the timeline in the history file. Re-check any in-flight native
/// view before and after publishing, and never roll back over a newer writer.
#[cfg(any(chaos_p67_v4, test))]
pub(super) fn single(view: View<'_>, ready: impl Fn() -> Result<(), i32>) -> Result<(), i32> {
    view.stage(view.next)?;
    ready()?;
    view.replace(view.original)?;
    let result = matches(view.path, view.next).and_then(|()| ready());
    if result.is_err() && view.restore().is_err() {
        return Err(-117);
    }
    result
}
