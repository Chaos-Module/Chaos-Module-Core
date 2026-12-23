//! UI-thread-only v4 input lifetime. The native v4 build exposes reader
//! detachment and timer suspension. No input destructor has been verified.
//! Keep one inert device across activations, never a Cube callback or sensor.
use super::{data_range, diag, release, set_period, Reader, S};
use core::{mem::transmute, ptr};

const NODE_BYTES: usize = 0x16c;
static mut DEVICE: u32 = 0;
static mut READER: u32 = 0;

unsafe fn word(p: u32, at: u32) -> u32 {
    ptr::read_volatile((p + at) as *const u32)
}

/// A retained address is not a lifetime guarantee. Resolve it from the live
/// list before reading the node, then check the timer's callback and owner.
unsafe fn scan_timer(input: u32) -> Option<u32> {
    if !data_range(input as usize, NODE_BYTES) {
        return None;
    }
    let next: unsafe extern "C" fn(u32) -> u32 = transmute(S.pointer_next);
    let mut live = next(0);
    for _ in 0..16 {
        if !data_range(live as usize, NODE_BYTES) {
            return None;
        }
        if live == input {
            let timer = word(input, 0x28);
            return (data_range(timer as usize, 24)
                && word(timer, 8) == S.pointer_scan as u32
                && word(timer, 12) == input)
                .then_some(timer);
        }
        live = next(live);
    }
    None
}

unsafe fn pause(timer: u32) {
    let pause: unsafe extern "C" fn(u32) = transmute(S.pointer_timer_pause);
    pause(timer);
}

pub(crate) unsafe fn create(callback: Reader) -> Option<u32> {
    diag::add(diag::V4_CREATE_CALLS, 1);
    if READER != 0 {
        diag::set(diag::V4_CREATE_STAGE, 1);
        diag::flush();
        return None;
    }
    let default_display: unsafe extern "C" fn() -> u32 = transmute(S.display_get_default);
    let display = default_display();
    diag::set(diag::V4_DISPLAY, display);
    if !data_range(display as usize, 0x308) {
        diag::set(diag::V4_CREATE_STAGE, 2);
        diag::flush();
        return None;
    }
    if DEVICE == 0 {
        let new: unsafe extern "C" fn() -> u32 = transmute(S.pointer_create);
        // Even a failed timer allocation can leave a node on the native list.
        // Do not accumulate another one each maintenance cycle.
        DEVICE = new();
    }
    let input = DEVICE;
    diag::set(diag::V4_DEVICE, input);
    let timer = match scan_timer(input) {
        Some(timer) => timer,
        None => {
            diag::set(diag::V4_CREATE_STAGE, 3);
            if data_range(input as usize, 0x30) {
                diag::set(diag::V4_INPUT_WORD0, ptr::read_volatile(input as *const u8) as u32);
                diag::set(diag::V4_INPUT_WORD4, word(input, 4));
                diag::set(diag::V4_DISPLAY_WORD24, word(input, 0x24));
            }
            diag::flush();
            return None;
        }
    };
    diag::set(diag::V4_TIMER, timer);
    diag::set(diag::V4_TIMER_WORD0, word(timer, 0));
    diag::set(diag::V4_TIMER_WORD8, word(timer, 8));
    diag::set(diag::V4_TIMER_WORD12, word(timer, 12));
    diag::set(diag::V4_INPUT_WORD0, ptr::read_volatile(input as *const u8) as u32);
    diag::set(diag::V4_INPUT_WORD4, word(input, 4));
    diag::set(diag::V4_DISPLAY_WORD24, word(input, 0x24));
    if word(input, 4) != 0 || ptr::read_volatile(input as *const u8) != 0 {
        diag::set(diag::V4_CREATE_STAGE, 4);
        diag::flush();
        return None;
    }
    pause(timer);
    let period_ok = set_period(timer, 20);
    diag::set(diag::V4_SET_PERIOD_OK, period_ok as u32);
    diag::set(diag::V4_TIMER_WORD0, word(timer, 0));
    diag::set(diag::V4_DISPLAY_WORD24, word(input, 0x24));
    if word(input, 0x24) != display || !period_ok {
        diag::set(diag::V4_CREATE_STAGE, 5);
        diag::flush();
        return None;
    }
    let kind: unsafe extern "C" fn(u32, u32) = transmute(S.pointer_type);
    let bind: unsafe extern "C" fn(u32, Reader) = transmute(S.pointer_reader);
    let resume: unsafe extern "C" fn(u32) = transmute(S.pointer_timer_resume);
    kind(input, 1);
    bind(input, callback);
    READER = callback as usize as u32;
    resume(timer);
    diag::set(diag::V4_CREATE_STAGE, 0x100);
    diag::add(diag::CURSOR_CREATE_OK, 1);
    diag::flush();
    Some(input)
}

pub(crate) unsafe fn destroy(input: u32) {
    diag::add(diag::V4_DESTROY_CALLS, 1);
    if input != DEVICE || READER == 0 {
        return;
    }
    let Some(timer) = scan_timer(input) else {
        return;
    };
    if word(input, 4) != READER {
        return;
    }
    pause(timer);
    release(input);
    let bind: unsafe extern "C" fn(u32, Option<Reader>) = transmute(S.pointer_reader);
    let kind: unsafe extern "C" fn(u32, u32) = transmute(S.pointer_type);
    bind(input, None);
    kind(input, 0);
    READER = 0;
}
