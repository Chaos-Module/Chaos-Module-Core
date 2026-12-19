// SPDX-License-Identifier: Apache-2.0
//! Bounded storage for local P67 views. The caller chooses a compile-time
//! allocation limit and remains responsible for the format and transaction.
const INVALID: i32 = -74;
const STALE: i32 = -116;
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

pub(crate) struct Buffer<const LIMIT: usize>(*mut u8, usize);
impl<const LIMIT: usize> Buffer<LIMIT> {
    pub fn zeroed(n: usize) -> Result<Self, i32> {
        if n == 0 {
            return Ok(Self(ptr::NonNull::<u8>::dangling().as_ptr(), 0));
        }
        if n > LIMIT {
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
impl<const LIMIT: usize> Drop for Buffer<LIMIT> {
    fn drop(&mut self) {
        if self.1 != 0 {
            unsafe {
                let free: unsafe extern "C" fn(*mut u8) = transmute(SYMBOLS.user_free);
                free(self.0)
            }
        }
    }
}
impl<const LIMIT: usize> Deref for Buffer<LIMIT> {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { slice::from_raw_parts(self.0, self.1) }
    }
}
impl<const LIMIT: usize> DerefMut for Buffer<LIMIT> {
    fn deref_mut(&mut self) -> &mut [u8] {
        unsafe { slice::from_raw_parts_mut(self.0, self.1) }
    }
}

pub(crate) struct File(pub(crate) i32);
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
    pub(crate) fn open(path: &[u8], flags: i32) -> Result<Self, i32> {
        if path.last() != Some(&0) || path[..path.len() - 1].contains(&0) {
            return Err(-22);
        }
        let fd = unsafe { platform::fs_open(path.as_ptr(), flags | FS_O_NOFOLLOW, 0o600) };
        if fd < 0 {
            return Err(if fs::missing_file(fd) { -2 } else { IO });
        }
        Ok(Self(fd))
    }
    pub(crate) fn seek(&self, pos: usize, whence: u32) -> Result<usize, i32> {
        let seek: unsafe extern "C" fn(i32, i64, u32) -> i64 =
            unsafe { transmute(SYMBOLS.capture_lseek) };
        let p = unsafe { seek(self.0, pos as i64, whence) };
        if whence == 0 && p != pos as i64 {
            return Err(IO);
        }
        usize::try_from(p).map_err(|_| IO)
    }
    pub(crate) fn read(&self, mut out: &mut [u8]) -> Result<(), i32> {
        while !out.is_empty() {
            let n = unsafe { platform::fs_read(self.0, out.as_mut_ptr().cast(), out.len() as u32) };
            if n <= 0 || n as usize > out.len() {
                return Err(IO);
            }
            out = &mut out[n as usize..];
        }
        Ok(())
    }
    pub(crate) fn matches(&self, data: &[u8]) -> Result<(), i32> {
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
    pub(crate) fn eof(&self) -> Result<(), i32> {
        let mut b = 0u8;
        match unsafe { platform::fs_read(self.0, (&mut b as *mut u8).cast(), 1) } {
            0 => Ok(()),
            1 => Err(STALE),
            _ => Err(IO),
        }
    }
    pub(crate) fn sync_close(mut self) -> Result<(), i32> {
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

pub(crate) fn load<const LIMIT: usize>(
    path: &[u8],
    limit: usize,
    optional: bool,
) -> Result<Buffer<LIMIT>, i32> {
    let file = match File::open(path, platform::O_RDONLY) {
        Err(-2) if optional => return Buffer::zeroed(0),
        r => r?,
    };
    let n = file.seek(0, 2)?;
    if n == 0 || n > limit {
        return Err(INVALID);
    }
    let mut bytes = Buffer::zeroed(n)?;
    file.seek(0, 0)?;
    file.read(&mut bytes)?;
    file.eof()?;
    Ok(bytes)
}

pub(crate) fn matches(path: &[u8], data: &[u8]) -> Result<(), i32> {
    match File::open(path, platform::O_RDONLY) {
        Err(-2) if data.is_empty() => Ok(()),
        r => r?.matches(data),
    }
}

pub(crate) fn stage(path: &[u8], data: &[u8]) -> Result<(), i32> {
    let file = File::open(
        path,
        platform::O_WRONLY | platform::O_CREAT | platform::O_TRUNC,
    )?;
    if !unsafe { crate::io::fs_write_all(file.0, data) } {
        return Err(IO);
    }
    file.sync_close()?;
    matches(path, data)
}
