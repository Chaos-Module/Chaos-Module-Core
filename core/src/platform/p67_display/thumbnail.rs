use super::{data_range, mem, SYMBOLS};

// Borrow the stock watch-face draw buffer for a single UI turn. Never retain
// a firmware pointer or sample whatever happens to be in the framebuffer.
pub(crate) unsafe fn thumbnail(out: &mut [u32; 84 * 120]) -> bool {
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
        acquire(336)
    };
    let give_back: unsafe extern "C" fn(*const u32) -> u32 =
        mem::transmute(SYMBOLS.dial_snapshot_return);
    if image.is_null() {
        return false;
    }
    let good = (|| {
        if !data_range(image as usize, 20)
            || *image & 0xffff != 0x0f19
            || *image.add(1) != (480 << 16 | 336)
        {
            return false;
        }
        let stride = (*image.add(2) & 0xffff) as usize;
        let data = *image.add(4) as usize;
        if !(1008..=2048).contains(&stride)
            || (*image.add(3) as usize) < stride * 480
            || !data_range(data, stride * 480)
        {
            return false;
        }
        let bytes = core::slice::from_raw_parts(data as *const u8, stride * 480);
        for (i, pixel) in out.iter_mut().enumerate() {
            let start = i / 84 * 4 * stride + (i % 84) * 12;
            let mut r = 0u32;
            let mut g = 0u32;
            let mut b = 0u32;
            for dy in 0..4 {
                let row = start + dy * stride;
                for x in (row..row + 12).step_by(3) {
                    b += bytes[x] as u32;
                    g += bytes[x + 1] as u32;
                    r += bytes[x + 2] as u32;
                }
            }
            *pixel = 0xff000000 | ((r + 8) >> 4) << 16 | ((g + 8) >> 4) << 8 | ((b + 8) >> 4);
        }
        true
    })();
    give_back(image) == 1 && good
}
