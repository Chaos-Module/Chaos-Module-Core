// SPDX-License-Identifier: Apache-2.0
//! BGR888 framebuffer. Validate the live plane before each worker read.
use crate::{generated_symbols::SYMBOLS, platform};
use core::{mem, ptr};

pub(crate) fn power() -> u8 {
    unsafe { ptr::read_volatile(SYMBOLS.power_state as *const u8) }
}
pub(crate) unsafe fn seek(fd: i32, offset: u32) -> bool {
    let f: unsafe extern "C" fn(i32, i64, u32) -> i64 = mem::transmute(SYMBOLS.capture_lseek);
    f(fd, offset as i64, 0) == offset as i64
}
pub(crate) unsafe fn ioctl(fd: i32, request: u32, arg: usize) -> i32 {
    let f: unsafe extern "C" fn(i32, u32, usize) -> i32 = mem::transmute(SYMBOLS.nuttx_ioctl);
    f(fd, request, arg)
}
const WIDTH: u32 = chaos_ui::THEME.screen_w as u32;
const HEIGHT: u32 = chaos_ui::THEME.screen_h as u32;
pub(crate) const FRAME_SIZE: usize = (WIDTH * HEIGHT * 3) as usize;
// One descriptor per capture job. Plane offsets can change on every
// page flip, so only the fd is reused, never the validated layout.
pub(crate) struct Framebuffer(i32);

impl Framebuffer {
    pub(crate) unsafe fn open() -> Option<Self> {
        let fd = platform::fs_open(b"/dev/fb0\0".as_ptr(), platform::O_RDONLY, 0);
        (fd >= 0).then(|| Self(fd))
    }

    pub(crate) unsafe fn snapshot(&self, frame: &mut [u8; FRAME_SIZE]) -> bool {
        let fd = self.0;
        let mut video = [0u32; 16];
        let mut plane = [0u32; 16];
        if ioctl(fd, 0x2801, video.as_mut_ptr() as usize) < 0
            || ioctl(fd, 0x2802, plane.as_mut_ptr() as usize) < 0
        {
            return false;
        }
        let stride = plane[2] & 0xffff;
        if video[0] & 255 != 12
            || video[0] >> 16 != WIDTH
            || video[1] & 65535 != HEIGHT
            || stride != WIDTH * 3
            || plane[2] >> 24 != 24
            || plane[5] != 0
        {
            return false;
        }
        let Some(offset) = plane[6].checked_mul(stride) else {
            return false;
        };
        if offset
            .checked_add(FRAME_SIZE as u32)
            .is_none_or(|n| n > plane[1])
            || !seek(fd, offset)
        {
            return false;
        }
        let mut used = 0;
        while used < frame.len() {
            let remain = frame.len() - used;
            let n = platform::fs_read(fd, frame.as_mut_ptr().add(used).cast(), remain as u32);
            if n <= 0 || n as usize > remain {
                return false;
            }
            used += n as usize;
        }
        true
    }

    pub(crate) unsafe fn close(self) -> bool {
        platform::fs_close(self.0) == 0
    }
}
