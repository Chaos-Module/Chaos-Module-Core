// SPDX-License-Identifier: Apache-2.0
//! Translate between the owned animation scalars and the native launch ABI.
//! The v4 dispatcher copies 0x118 bytes even though IN/OUT use few fields.
use super::memory::{readable, word};
#[cfg(any(chaos_p67_v4, chaos_p65))]
use crate::generated_symbols::SYMBOLS as S;
use core::mem::transmute;

pub(super) const WORDS: usize = if cfg!(chaos_p67_v4) {
    70
} else if cfg!(chaos_p65) {
    12
} else {
    14
};
pub(super) const ARGS: usize = if cfg!(chaos_p67_v4) { 3 } else { 2 };
pub(super) type Scalars = [u32; 14];
pub(super) type Context = [u32; WORDS];
pub(super) type Arguments = [u32; ARGS];

fn callback(closing: bool) -> u32 {
    #[cfg(any(chaos_p67_v4, chaos_p65))]
    let pair = (S.transition_enter as u32, S.transition_leave as u32);
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    let pair = (0x0ca46249, 0x0ca462d9);
    if closing {
        pair.1
    } else {
        pair.0
    }
}

unsafe fn defaults() -> Context {
    #[cfg(any(chaos_p67_v4, chaos_p65))]
    let address = S.transition_init;
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    let address = 0x0ca45609usize;
    let init: unsafe extern "C" fn(*mut u32) = transmute(address);
    let mut native = [0; WORDS];
    init(native.as_mut_ptr());
    native
}

unsafe fn payload(pair: u32, closing: bool) -> Option<u32> {
    if pair == 0 {
        return Some(0);
    }
    if pair & 3 != 0 || !readable(pair, ARGS as u32 * 4) {
        return None;
    }
    #[cfg(chaos_p67_v4)]
    if word(pair, 8) != 0 {
        return None;
    }
    let function = word(pair, 0);
    let data = word(pair, 4);
    if function != callback(closing) && (function != 0 || data != 0) {
        return None;
    }
    if data == 0 || (!closing && data & 3 == 0 && readable(data, WORDS as u32 * 4)) {
        Some(data)
    } else {
        None
    }
}

unsafe fn standard() -> Scalars {
    #[cfg(any(chaos_p67_v4, chaos_p65))]
    let mut values = [0; 14];
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    let mut values = defaults();
    values[..4].fill(0x7fff);
    let (cx, cy) = if cfg!(chaos_p65) {
        (216, 257)
    } else {
        (168, 240)
    };
    values[9] = cx;
    values[10] = cy;
    values[11] = 200;
    values[12] = 0;
    values[13] = 0;
    values
}

/// A request with application data, a custom callback or borrowed OUT state
/// must stay synchronous. Never retain a caller's argument or list pointer.
pub(super) unsafe fn request(arg: u32, input: u32, output: u32) -> Option<Scalars> {
    if arg != 0 {
        return None;
    }
    payload(output, true)?;
    let data = payload(input, false)?;
    let mut values = standard();
    if data != 0 {
        // 031 has a 12-word context, with pivot two words earlier.
        // Copy only scalar fields used by the alpha/scale callbacks.
        #[cfg(chaos_p65)]
        {
            values[9] = word(data, 28);
            values[10] = word(data, 32);
        }
        #[cfg(chaos_p65)]
        let fields = 0..4;
        #[cfg(chaos_p67_v4)]
        let fields = (0..4).chain(9..11);
        #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
        let fields = 0..11;
        for i in fields {
            values[i] = word(data, i as u32 * 4);
        }
    } else {
        values[2] = 0x33;
    }
    Some(values)
}

pub(super) unsafe fn exit(previous: Scalars) -> Scalars {
    let mut close = standard();
    close[9..11].copy_from_slice(&previous[9..11]);
    close
}

pub(super) unsafe fn expand(values: &Scalars) -> Context {
    #[cfg(chaos_p65)]
    {
        let mut result = defaults();
        result[..4].copy_from_slice(&values[..4]);
        result[7..11].copy_from_slice(&values[9..13]);
        result
    }
    #[cfg(chaos_p67_v4)]
    {
        let mut result = defaults();
        result[..4].copy_from_slice(&values[..4]);
        result[9..13].copy_from_slice(&values[9..13]);
        result
    }
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    {
        *values
    }
}

pub(super) fn arguments(closing: bool, data: u32) -> Arguments {
    let mut args = [0; ARGS];
    args[0] = callback(closing);
    args[1] = data;
    args
}

pub(super) unsafe fn animate(object: u32, done: u32, closing: bool, values: &Scalars) {
    let f: unsafe extern "C" fn(u32, u32, *const u32) = transmute(callback(closing) as usize);
    let native = expand(values);
    f(object, done, native.as_ptr());
}

pub(super) unsafe fn opacity(object: u32, value: u8) {
    #[cfg(chaos_p65)]
    crate::platform::watch_display::home::set(object, 95, value as u32);
    #[cfg(chaos_p67_v4)]
    {
        let set: unsafe extern "C" fn(u32, u8, u32) = transmute(S.transition_opacity);
        set(object, value, 0);
    }
    #[cfg(not(any(chaos_p67_v4, chaos_p65)))]
    {
        let set: unsafe extern "C" fn(u32, u32, u32, u32) = transmute(0x002bd925usize);
        set(object, 95, value as u32, 0);
    }
}
