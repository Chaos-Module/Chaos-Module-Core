// SPDX-License-Identifier: Apache-2.0
use super::{data_range, SYMBOLS};
use core::mem;
#[path = "dial_pixels.rs"]
mod pixels;

const W: usize = crate::ui::SCREEN_W as usize;
const H: usize = crate::ui::SCREEN_H as usize;

// Borrow the stock watch-face draw buffer for a single UI turn. Never retain
// a firmware pointer or sample whatever happens to be in the framebuffer.
pub(crate) unsafe fn thumbnail(out: &mut [u32; W.div_ceil(4) * H.div_ceil(4)]) -> bool {
    with_dial(|bytes, stride| pixels::sample::<W, H>(bytes, stride, out))
}

// P65 presents each activity against an opaque black native surface. For
// clear panels copy the unfiltered dial, never the active activity itself.
#[cfg(chaos_p65)]
pub(crate) unsafe fn clear_dial(
    sample: &mut [u32; W.div_ceil(4) * H.div_ceil(4)],
    render: impl FnOnce(&[u32], &[u8], usize) -> bool,
) -> bool {
    with_dial(|bytes, stride| {
        pixels::sample::<W, H>(bytes, stride, sample) && render(sample, bytes, stride)
    })
}

#[cfg(chaos_p65)]
pub(crate) fn copy_dial(bytes: &[u8], stride: usize, out: &mut [u32]) -> bool {
    pixels::copy::<W, H>(bytes, stride, out)
}

unsafe fn with_dial(consume: impl FnOnce(&[u8], usize) -> bool) -> bool {
    #[cfg(not(chaos_p67_v4))]
    let image = {
        let acquire: unsafe extern "C" fn() -> *const u32 = mem::transmute(SYMBOLS.dial_snapshot);
        acquire()
    };
    #[cfg(chaos_p67_v4)]
    let image = {
        // This firmware may forcibly reclaim a busy buffer after the third
        // miss. Skip that frame instead. Preflight the same first-free order
        // as the native allocator, including the descriptor it will return.
        let Some(slot) = (0..3)
            .map(|i| SYMBOLS.dial_snapshot_pool + i * 80)
            .find(|slot| core::ptr::read_volatile((slot + 76) as *const u8) & 1 == 0)
        else {
            return false;
        };
        if !data_range(core::ptr::read_volatile(slot as *const usize), 20) {
            return false;
        }
        let acquire: unsafe extern "C" fn(u32) -> *const u32 =
            mem::transmute(SYMBOLS.dial_snapshot);
        acquire(W as u32)
    };
    let give_back: unsafe extern "C" fn(*const u32) -> u32 =
        mem::transmute(SYMBOLS.dial_snapshot_return);
    if image.is_null() {
        return false;
    }
    let good = (|| {
        if !data_range(image as usize, 20)
            || *image & 0xffff != 0x0f19
            || *image.add(1) != ((H as u32) << 16 | W as u32)
        {
            return false;
        }
        let stride = (*image.add(2) & 0xffff) as usize;
        let data = *image.add(4) as usize;
        if !(W * 3..=2048).contains(&stride)
            || (*image.add(3) as usize) < stride * H
            || !data_range(data, stride * H)
        {
            return false;
        }
        let bytes = core::slice::from_raw_parts(data as *const u8, stride * H);
        consume(bytes, stride)
    })();
    give_back(image) == 1 && good
}
