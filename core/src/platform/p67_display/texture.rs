// SPDX-License-Identifier: Apache-2.0
//! UI-owner buffers allocated by the same user heap that releases them.
//! A batch covers one synchronous update with no intervening display draw.
use super::{data_range, home, platform, SYMBOLS};
use core::{mem::transmute, ptr, slice};
const W: usize = crate::ui::SCREEN_W as usize;
const H: usize = crate::ui::SCREEN_H as usize;

#[derive(Default)]
pub(crate) struct Batch(Option<bool>);
impl Batch {
    unsafe fn idle(&mut self) -> bool {
        *self
            .0
            .get_or_insert_with(|| platform::p67_transitions::frame_fence())
    }
}

pub(crate) struct Buffer {
    data: *mut u32,
    capacity: usize,
}
impl Buffer {
    pub const EMPTY: Self = Self {
        data: ptr::null_mut(),
        capacity: 0,
    };
    pub unsafe fn prepare(&mut self, words: usize) -> Option<&mut [u32]> {
        if !(1..=W * H).contains(&words) {
            return None;
        }
        if self.capacity < words {
            let allocate: unsafe extern "C" fn(u32, u32) -> *mut u32 =
                transmute(SYMBOLS.user_memalign);
            let bytes = (words * 4).next_multiple_of(64);
            let p = allocate(64, bytes as u32);
            if p.is_null() {
                return None;
            }
            if !data_range(p as usize, bytes) || p as usize & 63 != 0 {
                let free: unsafe extern "C" fn(*mut u32) = transmute(SYMBOLS.user_free);
                free(p);
                return None;
            }
            p.write_bytes(0, bytes / 4);
            self.clear();
            self.data = p;
            self.capacity = bytes / 4;
        }
        Some(slice::from_raw_parts_mut(self.data, words))
    }
    pub unsafe fn read<const N: usize>(&self) -> Option<&[u32; N]> {
        if self.capacity < N || self.data.is_null() {
            return None;
        }
        Some(&*self.data.cast())
    }
    pub unsafe fn clear(&mut self) {
        if !self.data.is_null() {
            let free: unsafe extern "C" fn(*mut u32) = transmute(SYMBOLS.user_free);
            free(self.data);
            *self = Self::EMPTY;
        }
    }
}

/// LVGL borrows a stable descriptor address. Only the pixel allocation moves.
/// Live instances must stay in their owner slots until the last view detaches.
#[repr(C, align(64))]
pub(crate) struct Texture {
    descriptor: [u32; 7],
    storage: Buffer,
}
impl Texture {
    pub const EMPTY: Self = Self {
        descriptor: [0; 7],
        storage: Buffer::EMPTY,
    };
    pub fn handle(&self) -> u32 {
        self.descriptor.as_ptr() as u32
    }
    pub unsafe fn read<const N: usize>(&self) -> Option<&[u32; N]> {
        if self.descriptor[3] as usize != N * 4 {
            return None;
        }
        self.storage.read()
    }
    pub unsafe fn paint(
        &mut self,
        batch: &mut Batch,
        w: usize,
        h: usize,
        premultiplied: bool,
        draw: impl FnOnce(&mut [u32]),
    ) -> Option<u32> {
        if !(1..=W).contains(&w) || !(1..=H).contains(&h) {
            return None;
        }
        if self.descriptor[0] != 0 {
            if !batch.idle() {
                return None;
            }
            home::drop_image(self.handle());
        }
        let pixels = self.storage.prepare(w * h)?;
        draw(pixels);
        home::clean_buf(pixels.as_ptr().cast(), w * h * 4);
        self.descriptor = [
            if premultiplied { 0x11019 } else { 0x1019 },
            ((h as u32) << 16) | w as u32,
            (4 * w) as u32,
            (4 * w * h) as u32,
            pixels.as_ptr() as u32,
            0,
            0,
        ];
        home::clean(self);
        Some(self.handle())
    }
    /// Build an immutable I8 descriptor in a detached slot. Keep the palette
    /// and index plane together so state changes need no full-size ARGB copy.
    #[cfg(chaos_p65)]
    pub unsafe fn indexed(
        &mut self,
        batch: &mut Batch,
        w: u8,
        h: u8,
        decode: impl FnOnce(&mut [u8]) -> bool,
    ) -> Option<u32> {
        if w == 0 || h == 0 || !self.retire(batch) {
            return None;
        }
        let bytes = 1024 + usize::from(w) * usize::from(h);
        let storage = self.storage.prepare(bytes.div_ceil(4))?;
        let payload = slice::from_raw_parts_mut(storage.as_mut_ptr().cast(), bytes);
        if !decode(payload) {
            self.storage.clear();
            return None;
        }
        home::clean_buf(payload.as_ptr(), bytes);
        self.descriptor = [
            0x0a19,
            u32::from(h) << 16 | u32::from(w),
            u32::from(w),
            bytes as u32,
            payload.as_ptr() as u32,
            0,
            0,
        ];
        home::clean(self);
        Some(self.handle())
    }
    /// Return false when a busy GPU requires deferred retirement. No frees
    /// are issued from a delete callback or while a view is still attached.
    pub unsafe fn retire(&mut self, batch: &mut Batch) -> bool {
        if self.descriptor[0] != 0 {
            if !batch.idle() {
                return false;
            }
            home::drop_image(self.handle());
            self.descriptor = [0; 7];
        }
        self.storage.clear();
        true
    }
}
