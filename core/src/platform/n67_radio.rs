//! N67 Bluetooth GAP local-name host. The handle is the bttool GET/SET handle.
//! Calls are synchronous to the UI; the underlying stack may apply asynchronously.
use super::native_modules::delay;
use crate::generated_symbols::SYMBOLS;
use core::{ffi::c_void, mem, ptr, slice};

static mut ORIGINAL: [u8; 64] = [0; 64];
static mut APPLIED: [u8; 64] = [0; 64];
static mut ORIGINAL_LEN: usize = 0;
static mut APPLIED_LEN: usize = 0;
static mut HELD: bool = false;
static mut OWNER: u32 = 0;
static mut INIT_TRIED: bool = false;

unsafe fn handle() -> *mut c_void {
    ptr::read_volatile(SYMBOLS.bt_gap_handle_slot as *const *mut c_void)
}

/// bttool normally creates this context lazily when its GAP command is used.
/// Do the same two firmware calls before the first name access.
unsafe fn ensure_handle() -> bool {
    if !handle().is_null() {
        return true;
    }
    if INIT_TRIED {
        return false;
    }
    INIT_TRIED = true;
    let create: unsafe extern "C" fn() -> usize =
        mem::transmute(SYMBOLS.bt_gap_context_create);
    let context = create();
    if context == 0 {
        return false;
    }
    ptr::write_volatile(SYMBOLS.bt_gap_context_slot as *mut usize, context);
    let init: unsafe extern "C" fn(usize, usize, usize) =
        mem::transmute(SYMBOLS.bt_gap_handle_init);
    init(
        context,
        SYMBOLS.bt_gap_handle_slot,
        SYMBOLS.bt_gap_init_descriptor,
    );
    !handle().is_null()
}

/// Returns the current name length, leaving a NUL-terminated copy in `out`.
unsafe fn current(out: &mut [u8; 64]) -> Option<usize> {
    if !ensure_handle() {
        return None;
    }
    let handle = handle();
    if handle.is_null() {
        return None;
    }
    let get: unsafe extern "C" fn(*mut c_void) -> *const u8 =
        mem::transmute(SYMBOLS.bt_gap_local_name_get);
    let name = get(handle);
    if name.is_null() {
        return None;
    }
    let mut n = 0;
    while n < 64 && name.add(n).read() != 0 {
        n += 1;
    }
    if n == 0 || n == 64 {
        return None;
    }
    out.fill(0);
    out[..n].copy_from_slice(slice::from_raw_parts(name, n));
    Some(n)
}

unsafe fn set(name: &[u8]) -> i32 {
    let handle = handle();
    if handle.is_null() {
        return -19;
    }
    if name.len() > 63 || name.contains(&0) {
        return -22;
    }
    let mut text = [0u8; 64];
    text[..name.len()].copy_from_slice(name);
    let set: unsafe extern "C" fn(*mut c_void, *const u8, u8) -> i32 =
        mem::transmute(SYMBOLS.bt_gap_local_name_set);
    set(handle, text.as_ptr(), (name.len() + 1) as u8)
}

fn same(a: &[u8; 64], a_len: usize, b: &[u8; 64], b_len: usize) -> bool {
    a_len == b_len && a[..a_len] == b[..b_len]
}

pub(crate) unsafe fn snapshot(out: *mut u8, capacity: u32) -> i32 {
    if out.is_null() || capacity < 64 {
        return -22;
    }
    let mut name = [0u8; 64];
    let Some(n) = current(&mut name) else {
        return -5;
    };
    ptr::copy_nonoverlapping(name.as_ptr(), out, n);
    out.add(n).write(0);
    n as i32
}

pub(crate) unsafe fn rename(owner: u32, name: &[u8]) -> i32 {
    if !ensure_handle() {
        return -5;
    }
    let mut before = [0u8; 64];
    let Some(before_len) = current(&mut before) else {
        return -5;
    };
    if name.is_empty() {
        if !HELD || OWNER != owner {
            return 0;
        }
        let mut now = [0u8; 64];
        let Some(now_len) = current(&mut now) else {
            return -5;
        };
        if !same(&now, now_len, &APPLIED, APPLIED_LEN) {
            HELD = false;
            OWNER = 0;
            return 0;
        }
        let mut original = [0u8; 64];
        original.copy_from_slice(&ORIGINAL);
        let rc = set(&original[..ORIGINAL_LEN]);
        if rc != 0 {
            return -5;
        }
        HELD = false;
        OWNER = 0;
        return 0;
    }
    if name.len() > 31
        || core::str::from_utf8(name).map_or(true, |s| s.chars().any(char::is_control))
    {
        return -22;
    }
    if HELD && OWNER != owner {
        return -16;
    }
    let mut wanted = [0u8; 64];
    wanted[..name.len()].copy_from_slice(name);
    if same(&before, before_len, &wanted, name.len()) {
        return 0;
    }
    let rc = set(name);
    if rc != 0 {
        return -5;
    }
    if !HELD {
        ORIGINAL.copy_from_slice(&before);
        ORIGINAL_LEN = before_len;
        HELD = true;
        OWNER = owner;
    }
    APPLIED.copy_from_slice(&wanted);
    APPLIED_LEN = name.len();
    // Let the Bluetooth worker publish the new string before the Cube repaints.
    for _ in 0..200 {
        delay(1000);
        let mut now = [0u8; 64];
        if current(&mut now).is_some_and(|n| same(&now, n, &wanted, name.len())) {
            break;
        }
    }
    0
}
