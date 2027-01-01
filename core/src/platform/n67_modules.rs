//! Exact N67 backend for build-approved independent flat bundles.
//! Images remain resident until reboot. No Lua buffer or P67 loader is involved.
use crate::{generated_symbols::{SYMBOLS, FS_O_NOFOLLOW}, platform};
#[cfg(feature = "p2-probe")]
use chaos_sdk::{Header, ModuleDescriptor};
use core::{cell::UnsafeCell, ffi::c_void, mem, ptr, sync::atomic::{AtomicBool, Ordering}};

pub(crate) type Entry = extern "C" fn(i32, *mut *mut u8) -> i32;
pub(crate) enum LoadError { Failed, BadDescriptor }

type Materialize = unsafe extern "C" fn(*const u8, u32, *mut u8, u32, u32, *mut u32) -> i32;

extern "C" {
    #[cfg(feature = "p2-probe")]
    fn chaos_n67_materialize_module(input: *const u8, length: u32, output: *mut u8,
        capacity: u32, base: u32, descriptor: *mut u32) -> i32;
    #[cfg(feature = "cube-intake")]
    fn chaos_n67_materialize_cube(input: *const u8, length: u32, output: *mut u8,
        capacity: u32, base: u32, descriptor: *mut u32) -> i32;
}

pub(crate) fn delay(us: u32) {
    let call: unsafe extern "C" fn(u32) -> i32 = unsafe { mem::transmute(SYMBOLS.nuttx_usleep) };
    unsafe { call(us); }
}
/// Monotonic milliseconds from the target's own clock; `None` on a bad read.
pub(crate) fn monotonic_ms() -> Option<u64> {
    #[repr(C)]
    struct Timespec {
        seconds: i64,
        nanoseconds: i32,
    }
    let read: unsafe extern "C" fn(u32, *mut Timespec) -> i32 =
        unsafe { mem::transmute(SYMBOLS.nuttx_clock_gettime) };
    let mut time = Timespec {
        seconds: 0,
        nanoseconds: 0,
    };
    const CLOCK_MONOTONIC: u32 = 1;
    if unsafe { read(CLOCK_MONOTONIC, &mut time) } != 0
        || !(0..1_000_000_000).contains(&time.nanoseconds)
    {
        return None;
    }
    u64::try_from(time.seconds)
        .ok()?
        .checked_mul(1000)?
        .checked_add(time.nanoseconds as u64 / 1_000_000)
}

pub(crate) fn unlink_if_present(path: &[u8]) -> bool {
    let unlink: unsafe extern "C" fn(*const u8) -> i32 = unsafe { mem::transmute(SYMBOLS.nuttx_unlink) };
    let errno: unsafe extern "C" fn() -> *const i32 = unsafe { mem::transmute(SYMBOLS.nuttx_errno_location) };
    unsafe { unlink(path.as_ptr()) == 0 || errno().read() == 2 }
}
pub(crate) fn missing_file(result:i32)->bool {
    let errno:unsafe extern "C" fn()->*const i32=unsafe {mem::transmute(SYMBOLS.nuttx_errno_location)};
    result == -2 || (result == -1 && unsafe {errno().read()} == 2)
}

pub(crate) fn rename_path(from: &[u8], to: &[u8]) -> bool {
    let rename: unsafe extern "C" fn(*const u8, *const u8) -> i32 = unsafe { mem::transmute(SYMBOLS.nuttx_rename) };
    unsafe { rename(from.as_ptr(), to.as_ptr()) == 0 }
}
unsafe extern "C" fn worker(context: *mut c_void) -> *mut c_void {
    let entry: Entry = mem::transmute(context);
    entry(0, ptr::null_mut());
    ptr::null_mut()
}
pub(crate) unsafe fn spawn(name: &'static [u8], entry: Entry) -> i32 {
    spawn_with_stack(name, entry, 16384)
}
pub(crate) unsafe fn spawn_with_stack(_: &'static [u8], entry: Entry, stack_bytes: u32) -> i32 {
    let init: unsafe extern "C" fn(*mut u32) -> i32 = mem::transmute(SYMBOLS.nuttx_pthread_attr_init);
    let stack: unsafe extern "C" fn(*mut u32, u32) -> i32 = mem::transmute(SYMBOLS.nuttx_pthread_attr_setstacksize);
    let create: unsafe extern "C" fn(*mut u32, *const u32,
        unsafe extern "C" fn(*mut c_void) -> *mut c_void, *mut c_void) -> i32 =
        mem::transmute(SYMBOLS.nuttx_pthread_create);
    let mut attr = [0; 3];
    let mut thread = 0;
    if init(attr.as_mut_ptr()) != 0 || stack(attr.as_mut_ptr(), stack_bytes) != 0 { return -1; }
    let result = create(&mut thread, attr.as_ptr(), worker, entry as *mut c_void);
    if result == 0 { 1 } else { -result.abs() }
}

unsafe fn allocate(size: u32) -> *mut u8 {
    let call: unsafe extern "C" fn(u32, u32) -> *mut u8 = mem::transmute(SYMBOLS.user_memalign);
    call(32, (size + 31) & !31)
}
unsafe fn free(p: *mut u8) {
    let call: unsafe extern "C" fn(*mut u8) = mem::transmute(SYMBOLS.user_free);
    call(p);
}

// MPU regions are a scarce firmware-wide resource (eight on this target).
// Keep independent validated images in aligned slices of owned allocations,
// rather than spending a hardware region on every Cube. Never map intervening
// heap memory, and never return published code to the allocator before reboot.
// .190 Full with the separate signed slot requires 3 small 64 KiB
// allocations in addition to the dictionary. Reserve a single bounded
// small-image arena so that the last verified update can still load.
const ARENA_BYTES: u32 = 160 * 1024;
#[derive(Clone, Copy)]
struct Arena { base: *mut u8, capacity: u32, used: u32 }
const EMPTY_ARENA: Arena = Arena { base: ptr::null_mut(), capacity: 0, used: 0 };
struct Arenas(UnsafeCell<[Arena; 8]>);
// All access, including materialization into an unpublished slice, holds LOCK.
unsafe impl Sync for Arenas {}
static ARENAS: Arenas = Arenas(UnsafeCell::new([EMPTY_ARENA; 8]));
static LOCK: AtomicBool = AtomicBool::new(false);
struct LoadGuard;
impl Drop for LoadGuard {
    fn drop(&mut self) { LOCK.store(false, Ordering::Release); }
}
struct Reservation { index: usize, arena: Arena, size: u32, committed: bool }
impl Reservation {
    unsafe fn new(size: u32) -> Option<Self> {
        let size = size.checked_add(31)? & !31;
        let arenas = &*ARENAS.0.get();
        let index = arenas.iter().position(|a| !a.base.is_null() && a.capacity - a.used >= size)
            .or_else(|| arenas.iter().position(|a| a.base.is_null()))?;
        let mut arena = arenas[index];
        if arena.base.is_null() {
            arena.capacity = size.max(ARENA_BYTES);
            arena.base = allocate(arena.capacity);
            if arena.base.is_null() { return None; }
            ptr::write_bytes(arena.base, 0, arena.capacity as usize);
        }
        Some(Self { index, arena, size, committed: false })
    }
    unsafe fn base(&self) -> *mut u8 { self.arena.base.add(self.arena.used as usize) }
    unsafe fn commit(mut self) -> bool {
        if self.arena.used == 0 && !map_code(self.arena.base as u32, self.arena.capacity) {
            return false;
        }
        // Existing regions need cache publication for each newly written image.
        if self.arena.used != 0 { publish_code(); }
        self.arena.used += self.size;
        (*ARENAS.0.get())[self.index] = self.arena;
        self.committed = true;
        true
    }
}
impl Drop for Reservation {
    fn drop(&mut self) {
        if !self.committed { unsafe {
            if self.arena.used == 0 { free(self.arena.base); }
            else { ptr::write_bytes(self.base(), 0, self.size as usize); }
        } }
    }
}
unsafe fn read_exact(fd: i32, output: *mut u8, length: u32) -> bool {
    let mut done = 0;
    while done < length {
        let got = platform::fs_read(fd, output.add(done as usize).cast(), length-done);
        if got <= 0 || got as u32 > length-done { return false; }
        done += got as u32;
    }
    true
}

unsafe fn map_code(base: u32, size: u32) -> bool {
    let alloc: unsafe extern "C" fn() -> u32 = mem::transmute(SYMBOLS.mpu_alloc);
    let configure: unsafe extern "C" fn(u32,u32,u32,u32,u32) -> i32 = mem::transmute(SYMBOLS.mpu_config);
    let release: unsafe extern "C" fn(u32) = mem::transmute(SYMBOLS.mpu_release);
    let saved: u32;
    // Protect bitmap selection, RNR and configuration as one transaction.
    core::arch::asm!("mrs {s}, primask", "cpsid i", s=out(reg) saved);
    let region = alloc();
    let ok = region < 8 && configure(region, base, (size+31)&!31, 0, 1) == 0;
    if !ok && region < 8 {
        (0xE000ED98 as *mut u32).write_volatile(region);
        (0xE000EDA0 as *mut u32).write_volatile(0);
        core::arch::asm!("dsb sy", "isb sy");
        release(region);
    }
    core::arch::asm!("msr primask, {s}", s=in(reg) saved);
    if ok { publish_code(); }
    ok
}

unsafe fn publish_code() {
    let cache: unsafe extern "C" fn(u32) = mem::transmute(SYMBOLS.cache_publish);
    cache(0); cache(1);
    core::arch::asm!("dsb sy", "isb sy");
}

unsafe fn load_image<T>(
    path: &[u8],
    materialize: Materialize,
    verify: impl FnOnce(&[u8]) -> bool,
    descriptor_at: impl FnOnce(u32, u32, u32) -> Option<T>,
) -> Result<T, LoadError> {
    if LOCK.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        return Err(LoadError::Failed);
    }
    let _guard = LoadGuard;
    let fd = platform::fs_open(path.as_ptr(), platform::O_RDONLY | FS_O_NOFOLLOW, 0);
    if fd < 0 { return Err(LoadError::Failed); }
    let mut header = [0u8; 80];
    let mut input = ptr::null_mut();
    let mut reservation = None;
    let result = (|| {
        if !read_exact(fd, header.as_mut_ptr(), 80) { return Err(LoadError::Failed); }
        let word = |at: usize| u32::from_le_bytes(header[at..at+4].try_into().unwrap());
        let (size, length) = (word(48), word(68));
        if !(40..=1024*1024).contains(&size) || !(80..=1024*1024).contains(&length) {
            return Err(LoadError::Failed);
        }
        input = allocate(length);
        if input.is_null() { return Err(LoadError::Failed); }
        ptr::copy_nonoverlapping(header.as_ptr(), input, 80);
        if !read_exact(fd, input.add(80), length-80) { return Err(LoadError::Failed); }
        let mut extra = 0u8;
        if platform::fs_read(fd, (&mut extra as *mut u8).cast(), 1) != 0 { return Err(LoadError::Failed); }
        if !verify(core::slice::from_raw_parts(input, length as usize)) {
            return Err(LoadError::Failed);
        }
        reservation = Some(Reservation::new(size).ok_or(LoadError::Failed)?);
        let resident = reservation.as_ref().unwrap().base();
        let mut descriptor = 0u32;
        if materialize(input, length, resident, size, resident as u32, &mut descriptor) != 0 {
            return Err(LoadError::BadDescriptor);
        }
        let callbacks = descriptor_at(resident as u32, size, descriptor).ok_or(LoadError::BadDescriptor)?;
        Ok(callbacks)
    })();
    let closed = platform::fs_close(fd) == 0;
    if !input.is_null() { free(input); }
    match result {
        Ok(callbacks) if closed && reservation.take().unwrap().commit() => Ok(callbacks),
        Err(error) => Err(error),
        _ => Err(LoadError::Failed),
    }
}

#[cfg(feature = "p2-probe")]
pub(crate) unsafe fn load(path: &[u8], _: &'static [u8]) -> Result<*const ModuleDescriptor, LoadError> {
    load_image(path, chaos_n67_materialize_module, |_| true, |start, size, descriptor| {
        let end = start.checked_add(size)?;
        if size < 48 || descriptor & 3 != 0 || descriptor < start || descriptor > end - 48
            || !(descriptor as *const Header).read().accepts::<ModuleDescriptor>()
        {
            return None;
        }
        for offset in [40, 44] {
            let callback = ((descriptor + offset) as *const u32).read();
            if callback & 1 == 0 || callback & !1 < start + 48 || callback & !1 >= end {
                return None;
            }
        }
        Some(descriptor as *const ModuleDescriptor)
    })
}

#[cfg(feature = "cube-intake")]
pub(crate) fn load_cube(
    path: &[u8], id: &[u8], length: usize, digest: &[u8; 32],
) -> crate::cube_abi::Registration {
    use crate::cube_abi::{read_descriptor, Registration};
    use sha2::{Digest, Sha256};

    let result = unsafe {
        load_image(path, chaos_n67_materialize_cube, |image| {
            image.len() == length && <[u8; 32]>::from(Sha256::digest(image)) == *digest
        }, |start, size, descriptor| {
            read_descriptor(start as usize, size as usize, descriptor as usize, id)
                .and_then(|resident| resident.with_flat_writable())
        })
    };
    match result {
        Ok(resident) => Registration::Accepted(resident),
        Err(LoadError::Failed) => Registration::NotLoaded,
        Err(LoadError::BadDescriptor) => Registration::Rejected,
    }
}
