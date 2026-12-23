// SPDX-License-Identifier: Apache-2.0
//! TEMP(p67-v4): field diagnostics for GyroPointer. Writes 72 little-endian
//! u32 slots as hex to /data/chaos/gyro-diag.txt on the UI thread. Remove
//! once the 053 sensor/input path has been verified.
use core::sync::atomic::{AtomicU32, Ordering};

pub(crate) const SLOTS: usize = 72;
static WORDS: [AtomicU32; SLOTS] = [const { AtomicU32::new(0) }; SLOTS];

pub(crate) const MAGIC: usize = 0;
pub(crate) const VERSION: usize = 1;
pub(crate) const MAINTAIN_CALLS: usize = 2;
pub(crate) const START_TRIES: usize = 3;
pub(crate) const START_STAGE: usize = 4;
pub(crate) const CURSOR_CREATE_OK: usize = 5;
pub(crate) const HW_CREATE_OK: usize = 6;
pub(crate) const HOME_LISTEN_OK: usize = 7;
pub(crate) const FRAME_CALLS: usize = 8;
pub(crate) const FRAME_POWER_NOT2: usize = 9;
pub(crate) const FRAME_CLOCK_NONE: usize = 10;
pub(crate) const CADENCE_FAIL: usize = 11;
pub(crate) const SAMPLE_OK: usize = 12;
pub(crate) const SAMPLE_DISCONNECT: usize = 13;
pub(crate) const SAMPLE_QUIET: usize = 14;
pub(crate) const OPEN_CALLS: usize = 15;
pub(crate) const OPEN_FD: usize = 16;
pub(crate) const OPEN_PATH_INDEX: usize = 17;
pub(crate) const OPEN_ERR_0: usize = 18;
pub(crate) const OPEN_ERR_1: usize = 19;
pub(crate) const IOCTL_RC: usize = 20;
pub(crate) const POLL_CALLS: usize = 21;
pub(crate) const POLL_NEW: usize = 22;
pub(crate) const POLL_EMPTY: usize = 23;
pub(crate) const POLL_BACKLOG: usize = 24;
pub(crate) const POLL_FAULT: usize = 25;
pub(crate) const FIRST_READ_SIZE: usize = 26;
pub(crate) const FIRST_TS_LOW: usize = 27;
pub(crate) const FIRST_TS_HIGH: usize = 28;
pub(crate) const FIRST_X_BITS: usize = 29;
pub(crate) const FIRST_Y_BITS: usize = 30;
pub(crate) const FIRST_Z_BITS: usize = 31;
pub(crate) const FIRST_TEMP_BITS: usize = 32;
pub(crate) const FIRST_STATUS: usize = 33;
pub(crate) const LAST_TS_LOW: usize = 34;
pub(crate) const LAST_TS_HIGH: usize = 35;
pub(crate) const LAST_DELTA_X: usize = 36;
pub(crate) const LAST_DELTA_Y: usize = 37;
pub(crate) const MOTION_CALLS: usize = 38;
pub(crate) const MOTION_ENABLE_CALLS: usize = 39;
pub(crate) const MOTION_DISABLE_CALLS: usize = 40;
pub(crate) const READ_CALLS: usize = 41;
pub(crate) const READ_NO_DEV: usize = 42;
pub(crate) const READ_BAD_INPUT: usize = 43;
pub(crate) const READ_PARKED: usize = 44;
pub(crate) const READ_FRAME_CALLS: usize = 45;
pub(crate) const POWER_RAW: usize = 46;
pub(crate) const ROTATION: usize = 47;
pub(crate) const V4_CREATE_CALLS: usize = 48;
pub(crate) const V4_CREATE_STAGE: usize = 49;
pub(crate) const V4_DISPLAY: usize = 50;
pub(crate) const V4_DEVICE: usize = 51;
pub(crate) const V4_TIMER: usize = 52;
pub(crate) const V4_INPUT_WORD0: usize = 53;
pub(crate) const V4_INPUT_WORD4: usize = 54;
pub(crate) const V4_DISPLAY_WORD24: usize = 55;
pub(crate) const V4_TIMER_WORD0: usize = 56;
pub(crate) const V4_TIMER_WORD8: usize = 57;
pub(crate) const V4_TIMER_WORD12: usize = 58;
pub(crate) const V4_SET_PERIOD_OK: usize = 59;
pub(crate) const V4_DESTROY_CALLS: usize = 60;
pub(crate) const ACTIVE_OWNER: usize = 61;
pub(crate) const LAST_CLOCK: usize = 62;
pub(crate) const READ_ATTEMPTS: usize = 63;
pub(crate) const LAST_READ_SIZE: usize = 64;
pub(crate) const LAST_POLL_RESULT: usize = 65;
pub(crate) const MAINTAIN_DEVICE_PRESENT: usize = 66;
pub(crate) const START_ERRORS: usize = 67;
pub(crate) const VALID_SAMPLE_COUNT: usize = 68;
pub(crate) const TOUCHING_CALLS: usize = 69;
pub(crate) const CURSOR_SHOW_CALLS: usize = 70;
pub(crate) const RESET_CALLS: usize = 71;

#[inline]
pub(crate) fn set(index: usize, value: u32) {
    if index < SLOTS {
        WORDS[index].store(value, Ordering::Relaxed);
    }
}

#[inline]
pub(crate) fn add(index: usize, value: u32) -> u32 {
    if index < SLOTS {
        WORDS[index].fetch_add(value, Ordering::Relaxed).wrapping_add(value)
    } else {
        0
    }
}

#[inline]
pub(crate) fn get(index: usize) -> u32 {
    if index < SLOTS {
        WORDS[index].load(Ordering::Relaxed)
    } else {
        0
    }
}

#[cfg(all(chaos_p67_v4, chaos_target_generated))]
pub(crate) fn flush() {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    set(MAGIC, 0x053A_0001);
    set(VERSION, 1);
    let mut out = [b' '; SLOTS * 9];
    for index in 0..SLOTS {
        let value = WORDS[index].load(Ordering::Relaxed);
        let base = index * 9;
        for digit in 0..8 {
            out[base + digit] = HEX[((value >> (28 - digit * 4)) & 15) as usize];
        }
        out[base + 8] = if index % 8 == 7 { b'\n' } else { b' ' };
    }
    unsafe {
        // Use only the platform VFS surface here. The v4 Rust probe links
        // cursor.rs without the rest of the Core crate, so it must not depend
        // on crate::io.
        let fd = super::platform::fs_open(
            b"/data/chaos/gyro-diag.txt\0".as_ptr(),
            super::platform::O_WRONLY | super::platform::O_CREAT | super::platform::O_TRUNC,
            0o644,
        );
        if fd >= 0 {
            let mut total = 0usize;
            while total < out.len() {
                let wrote = super::platform::fs_write(
                    fd,
                    out.as_ptr().add(total).cast(),
                    (out.len() - total) as u32,
                );
                if wrote <= 0 || wrote as usize > out.len() - total {
                    break;
                }
                total += wrote as usize;
            }
            super::platform::fs_close(fd);
        }
    }
}

#[cfg(not(all(chaos_p67_v4, chaos_target_generated)))]
pub(crate) fn flush() {}
