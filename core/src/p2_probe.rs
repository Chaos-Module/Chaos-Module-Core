//! Opt-in P2 load and UI-owner handoff. A one-shot request written after both
//! approved files are delivered enables the test on the next Core startup.

use crate::{
    io,
    modules::Registry,
    platform::{self, directory, native_modules},
};
use chaos_sdk::{IdentityField, ModuleDescriptor, NO_SPACE, UNAVAILABLE};
use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU8, Ordering},
};
use sha2::{Digest, Sha256};

struct Approved {
    id: &'static str,
    path: &'static [u8],
    name: &'static [u8],
    length: usize,
    digest: [u8; 32],
}

include!(env!("CHAOS_P2_SPECS"));

const REQUEST: &[u8] = b"/data/chaos/p2.request\0";
const RESULT: &[u8] = b"/data/chaos/p2.result\0";
const COUNT: usize = APPROVED.len();
static STARTED: AtomicBool = AtomicBool::new(false);
static DONE: AtomicBool = AtomicBool::new(false);
static TEST: AtomicBool = AtomicBool::new(false);
static RESULTS: [AtomicU8; COUNT] = [const { AtomicU8::new(0) }; COUNT];
static DESCRIPTORS: [AtomicPtr<ModuleDescriptor>; COUNT] =
    [const { AtomicPtr::new(ptr::null_mut()) }; COUNT];

// Only the one-shot UI-owner callback borrows this registry. The worker never
// invokes SDK callbacks or touches registry state.
static mut REGISTRY: Registry<COUNT> =
    Registry::with_directory(read_identity, directory::read_data_directory);

pub(crate) unsafe fn start() {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let timer = platform::lv_timer_create(finish, 150, ptr::null_mut());
    if timer.is_null() {
        return;
    }
    if native_modules::spawn(b"chaos.p2\0", worker) <= 0 {
        platform::lv_timer_del(timer);
    }
}

extern "C" fn worker(_argc: i32, _argv: *mut *mut u8) -> i32 {
    let mut marker = [0; 3];
    let request = unsafe { io::chaos_fs_read(REQUEST.as_ptr(), marker.as_mut_ptr(), 3) };
    if !(request == 1 && marker[0] == b'1' || request == 2 && marker[..2] == *b"1\n") {
        DONE.store(true, Ordering::Release);
        return 0;
    }
    TEST.store(true, Ordering::Relaxed);
    // An interrupted or rebooted probe does not retry on a subsequent startup.
    if !unsafe { io::fs_write_file(REQUEST.as_ptr(), b"0\n") } {
        DONE.store(true, Ordering::Release);
        return 0;
    }
    for (index, approved) in APPROVED.iter().enumerate() {
        if !file_matches(approved) {
            RESULTS[index].store(1, Ordering::Relaxed);
            continue;
        }
        match unsafe { native_modules::load(approved.path, approved.name) } {
            Some(descriptor) => DESCRIPTORS[index].store(descriptor.cast_mut(), Ordering::Relaxed),
            None => RESULTS[index].store(2, Ordering::Relaxed),
        }
    }
    DONE.store(true, Ordering::Release);
    0
}

fn file_matches(approved: &Approved) -> bool {
    let fd = unsafe { platform::fs_open(approved.path.as_ptr(), platform::O_RDONLY, 0) };
    if fd < 0 {
        return false;
    }
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 512];
    let mut total = 0;
    let valid = loop {
        let count =
            unsafe { platform::fs_read(fd, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
        if count == 0 {
            break total == approved.length && hash.finalize()[..] == approved.digest;
        }
        if count < 0 || count as usize > buffer.len() || count as usize > approved.length - total {
            break false;
        }
        let count = count as usize;
        total += count;
        hash.update(&buffer[..count]);
    };
    let closed = unsafe { platform::fs_close(fd) } == 0;
    closed && valid
}

unsafe extern "C" fn finish(timer: *mut c_void) {
    if !DONE.load(Ordering::Acquire) {
        return;
    }
    platform::lv_timer_del(timer);
    if !TEST.load(Ordering::Relaxed) {
        return;
    }

    let registry = &mut *ptr::addr_of_mut!(REGISTRY);
    let mut report = [0; COUNT * (chaos_sdk::MAX_TEXT + chaos_sdk::MAX_ID + 20)];
    let mut written = 0;
    for (index, approved) in APPROVED.iter().enumerate() {
        let descriptor = DESCRIPTORS[index].load(Ordering::Relaxed);
        let status = match RESULTS[index].load(Ordering::Relaxed) {
            1 => "unverified",
            2 => "load_failed",
            _ if descriptor.is_null() => "request_failed",
            _ if registry.register(approved.id, &*descriptor).is_err() => "bad_descriptor",
            _ if registry.set_enabled(approved.id, true).is_err() => "activation_failed",
            _ => "active",
        };
        let text = registry.active_text(approved.id).unwrap_or("");
        for word in [approved.id, "=", status, "\n", text, "\n"] {
            report[written..written + word.len()].copy_from_slice(word.as_bytes());
            written += word.len();
        }
    }
    io::fs_write_file(RESULT.as_ptr(), &report[..written]);
}

fn read_identity(field: IdentityField, out: &mut [u8]) -> Result<usize, i32> {
    let mut value = [0; 256];
    let found = match field {
        IdentityField::Model => platform::runtime_model(&mut value),
        IdentityField::Firmware => platform::runtime_property(b"ro.build.version\0", &mut value),
    };
    if !found {
        return Err(UNAVAILABLE);
    }
    let length = value
        .iter()
        .position(|&byte| byte == 0)
        .ok_or(UNAVAILABLE)?;
    let target = out.get_mut(..length).ok_or(NO_SPACE)?;
    target.copy_from_slice(&value[..length]);
    Ok(length)
}
