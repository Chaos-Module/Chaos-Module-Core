//! Task-owned Bluetooth service stream. P65 provides a PTY, P67 a local socket.

use crate::generated_symbols::SYMBOLS;
use core::{ffi::c_void, marker::PhantomData, mem};

#[cfg(not(chaos_p65))]
const AF_LOCAL: u16 = 1;
#[cfg(not(chaos_p65))]
const SOCK_STREAM: i32 = 1;
#[cfg(not(chaos_p65))]
pub(crate) const NONBLOCK: i32 = 0x800;
#[cfg(not(chaos_p65))]
pub(crate) const CLOEXEC: i32 = 0x80000;

#[cfg(not(chaos_p65))]
#[repr(C)]
pub(crate) struct Address {
    family: u16,
    name: [u8; 108],
}

#[cfg(not(chaos_p65))]
impl Address {
    pub(crate) fn new(name: &[u8]) -> Option<Self> {
        let nul = name.iter().position(|&byte| byte == 0)?;
        if nul == 0 || nul >= 108 {
            return None;
        }
        let mut address = Self {
            family: AF_LOCAL,
            name: [0; 108],
        };
        address.name[..nul].copy_from_slice(&name[..nul]);
        Some(address)
    }

    pub(crate) fn len() -> u32 {
        mem::size_of::<Self>() as u32
    }
}

#[cfg(not(chaos_p65))]
const _: () = assert!(mem::size_of::<Address>() == 110);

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
    const CLOCK_MONOTONIC: u32 = if cfg!(chaos_p67_v4) { 2 } else { 1 };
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Error {
    InvalidName,
    InvalidCount,
    PeerClosed,
    Os(i32),
}

fn errno() -> i32 {
    let get: unsafe extern "C" fn() -> *const i32 =
        unsafe { mem::transmute(SYMBOLS.nuttx_errno_location) };
    unsafe { get().read() }
}

pub(crate) struct Socket {
    fd: i32,
    task_owned: PhantomData<*mut ()>,
}

impl Socket {
    #[cfg(chaos_p65)]
    pub(crate) unsafe fn open(name: &[u8]) -> Result<Self, Error> {
        if !super::p65_pty::valid_path(name) {
            return Err(Error::InvalidName);
        }
        // RDWR | NONBLOCK | CLOEXEC. No create flag, and Drop closes on
        // every failure after open, including either termios operation.
        let fd = super::fs_open(name.as_ptr(), 0x443, 0);
        if fd < 0 {
            return Err(Error::Os(errno()));
        }
        let stream = Self::from_owned_fd(fd);
        if !super::p65_pty::configure(fd, mem::transmute(SYMBOLS.nuttx_ioctl)) {
            return Err(Error::Os(errno()));
        }
        Ok(stream)
    }

    #[cfg(not(chaos_p65))]
    /// The caller has validated the exact firmware and owns the proxy event.
    /// Radio identity and user approval are checked by the session owner.
    pub(crate) unsafe fn open(name: &[u8]) -> Result<Self, Error> {
        let address = Address::new(name).ok_or(Error::InvalidName)?;
        let socket = Self::new()?;
        let connect: unsafe extern "C" fn(i32, *const Address, u32) -> i32 =
            mem::transmute(SYMBOLS.nuttx_connect);
        if connect(socket.fd(), &address, Address::len()) == 0 {
            Ok(socket)
        } else {
            Err(Error::Os(errno()))
        }
    }

    #[cfg(not(chaos_p65))]
    pub(crate) unsafe fn new() -> Result<Self, Error> {
        let create: unsafe extern "C" fn(i32, i32, i32) -> i32 =
            mem::transmute(SYMBOLS.nuttx_socket);
        let fd = create(i32::from(AF_LOCAL), SOCK_STREAM | NONBLOCK | CLOEXEC, 0);
        if fd < 0 {
            Err(Error::Os(errno()))
        } else {
            Ok(Self::from_owned_fd(fd))
        }
    }

    /// Zero is a transient read. A zero return from the kernel is EOF.
    pub(crate) fn read(&self, bytes: &mut [u8]) -> Result<usize, Error> {
        if bytes.is_empty() {
            return Ok(0);
        }
        let read: unsafe extern "C" fn(i32, *mut c_void, u32) -> i32 =
            unsafe { mem::transmute(SYMBOLS.nuttx_read) };
        let count = unsafe { read(self.fd, bytes.as_mut_ptr().cast(), bytes.len() as u32) };
        if count == 0 {
            return Err(Error::PeerClosed);
        }
        io_count(count, bytes.len())
    }

    pub(crate) fn write(&self, bytes: &[u8]) -> Result<usize, Error> {
        let write: unsafe extern "C" fn(i32, *const c_void, u32) -> i32 =
            unsafe { mem::transmute(SYMBOLS.nuttx_write) };
        let count = unsafe { write(self.fd, bytes.as_ptr().cast(), bytes.len() as u32) };
        io_count(count, bytes.len())
    }

    pub(crate) fn fd(&self) -> i32 {
        self.fd
    }

    /// `fd` is a live descriptor exclusively owned by this task.
    pub(crate) unsafe fn from_owned_fd(fd: i32) -> Self {
        Self {
            fd,
            task_owned: PhantomData,
        }
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        let close: unsafe extern "C" fn(i32) -> i32 =
            unsafe { mem::transmute(SYMBOLS.nuttx_close) };
        unsafe { close(self.fd) };
    }
}

fn io_count(count: i32, length: usize) -> Result<usize, Error> {
    if count >= 0 {
        return if count as usize <= length {
            Ok(count as usize)
        } else {
            Err(Error::InvalidCount)
        };
    }
    match errno() {
        4 | 11 => Ok(0), // EINTR or EAGAIN
        error => Err(Error::Os(error)),
    }
}
