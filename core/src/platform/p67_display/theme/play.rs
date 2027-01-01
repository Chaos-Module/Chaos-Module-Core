//! Bounded streaming DGF1 player. Only the inactive descriptor may be
//! recycled. The caller detaches the live object before destroying a player.
use super::super::home;
use super::{frames::*, platform, S};
use core::{
    mem::{size_of, transmute},
    ptr,
};

pub(super) struct File(i32);
impl File {
    pub unsafe fn open(name: &[u8]) -> Result<Self, i32> {
        let f = platform::fs_open(
            name.as_ptr(),
            platform::O_RDONLY | crate::generated_symbols::FS_O_NOFOLLOW,
            0,
        );
        if f < 0 {
            return Err(if platform::native_modules::missing_file(f) {
                -2
            } else {
                -5
            });
        }
        Ok(File(f))
    }
    pub unsafe fn len(&self) -> Result<usize, i32> {
        let seek: unsafe extern "C" fn(i32, i64, u32) -> i64 = transmute(S.capture_lseek);
        usize::try_from(seek(self.0, 0, 2)).map_err(|_| -5)
    }
    pub unsafe fn read(&self, off: usize, mut bytes: &mut [u8]) -> Result<(), i32> {
        if !super::super::seek(self.0, off as u32) {
            return Err(-5);
        }
        while !bytes.is_empty() {
            let n = platform::fs_read(self.0, bytes.as_mut_ptr().cast(), bytes.len() as u32);
            if n <= 0 || n as usize > bytes.len() {
                return Err(-5);
            }
            bytes = &mut bytes[n as usize..];
        }
        Ok(())
    }
}
impl Drop for File {
    fn drop(&mut self) {
        unsafe {
            platform::fs_close(self.0);
        }
    }
}
#[repr(C, align(64))]
struct Buffer([u8; PIXELS + PALETTE_BYTES]);
#[repr(C)]
pub(super) struct Player {
    buffers: [Buffer; 2],
    descriptors: [[u32; 7]; 2],
    active: usize,
    meta: [u8; MAX_METADATA],
    bytes: usize,
    length: usize,
    frame: usize,
    elapsed: u32,
    last: u32,
}
static mut SCRATCH: [u8; MAX_ENCODED] = [0; MAX_ENCODED];
unsafe fn metadata(f: &File, meta: &mut [u8]) -> Result<(usize, usize), i32> {
    let len = f.len()?;
    f.read(0, &mut meta[..HEADER_BYTES])?;
    let n = metadata_len(meta).ok_or(-22)?;
    f.read(HEADER_BYTES, &mut meta[HEADER_BYTES..n])?;
    FrameIndex::parse(&meta[..n], len).ok_or(-22)?;
    Ok((len, n))
}
pub(super) unsafe fn check(name: &[u8]) -> Result<(), i32> {
    metadata(&File::open(name)?, &mut *ptr::addr_of_mut!(SCRATCH)).map(|_| ())
}
pub(super) unsafe fn release(p: *mut Player) {
    if p.is_null() {
        return;
    }
    let free: unsafe extern "C" fn(*mut Player) = transmute(S.user_free);
    for d in &(*p).descriptors {
        if d[0] != 0 {
            home::drop_image(d.as_ptr() as u32)
        }
    }
    free(p)
}
pub(super) unsafe fn next(pp: &mut *mut Player, name: &[u8], now: u32) -> Result<Option<u32>, i32> {
    if pp.is_null() {
        let alloc: unsafe extern "C" fn(u32, u32) -> *mut Player = transmute(S.user_memalign);
        let f = File::open(name)?;
        let p = alloc(64, size_of::<Player>() as u32);
        if p.is_null() {
            return Err(-12);
        }
        ptr::write_bytes(p, 0, 1);
        let (len, n) = match metadata(&f, &mut (*p).meta) {
            Ok(v) => v,
            Err(e) => {
                release(p);
                return Err(e);
            }
        };
        (*p).bytes = len;
        (*p).length = n;
        (*p).last = now;
        (*p).frame = usize::MAX;
        *pp = p;
    }
    let p = &mut **pp;
    let meta = FrameIndex::parse(&p.meta[..p.length], p.bytes).ok_or(-22)?;
    let delta = now.wrapping_sub(p.last);
    if delta < 150 {
        p.elapsed = p.elapsed.saturating_add(delta)
    }
    p.last = now;
    let frame = meta.frame_at(p.elapsed);
    if frame == p.frame {
        return Ok(None);
    }
    let (start, n) = meta.block(frame).ok_or(-22)?;
    let bytes = &mut (&mut *ptr::addr_of_mut!(SCRATCH))[..n];
    File::open(name)?.read(start, bytes)?;
    let target = p.active ^ 1;
    let d = &mut p.descriptors[target];
    if d[0] != 0 {
        home::drop_image(d.as_ptr() as u32)
    }
    let buf = &mut p.buffers[target];
    buf.0[..PALETTE_BYTES].copy_from_slice(meta.palette());
    if !decode(bytes, &mut buf.0[PALETTE_BYTES..]) {
        return Err(-22);
    }
    #[cfg(chaos_n67)]
    {
        *d = [
            10 | 96 << 10 | 96 << 21,
            buf.0.len() as u32,
            buf.0.as_ptr() as u32,
            0,
            0,
            0,
            0,
        ];
    }
    #[cfg(not(chaos_n67))]
    {
        *d = [
            0x0a19,
            96 << 16 | 96,
            96,
            buf.0.len() as u32,
            buf.0.as_ptr() as u32,
            0,
            0,
        ];
    }
    home::clean(buf);
    home::clean(d);
    p.active = target;
    p.frame = frame;
    Ok(Some(d.as_ptr() as u32))
}
