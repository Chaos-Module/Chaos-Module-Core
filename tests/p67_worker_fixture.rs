//! I/O surface for the standalone P67 worker probe. The test opens no
//! remote session and supplies no Cube files or approvals to the worker.

pub(crate) mod platform {
    pub(crate) use crate::generated_symbols::{
        FS_O_CREAT as O_CREAT, FS_O_RDONLY as O_RDONLY, FS_O_TRUNC as O_TRUNC,
        FS_O_WRONLY as O_WRONLY,
    };
    pub(crate) use crate::{identity, native_modules, p67_proxy, spp as p67_spp};
    use core::ffi::c_void;

    pub(crate) unsafe fn fs_open(_: *const u8, _: i32, _: i32) -> i32 {
        -2
    }
    pub(crate) unsafe fn fs_read(_: i32, _: *mut c_void, _: u32) -> i32 {
        -9
    }
    pub(crate) unsafe fn fs_close(_: i32) -> i32 {
        -9
    }
}

pub(crate) mod cube_intake {
    use crate::connect::{Mailbox, Module};

    pub(crate) fn connect_mailbox(_: Mailbox) -> Option<&'static [u8]> {
        None
    }
    pub(crate) fn connect_module(_: usize) -> Option<Module> {
        None
    }
}

pub(crate) mod io {
    pub(crate) unsafe fn fs_write_all(_: i32, _: &[u8]) -> bool {
        false
    }
}

pub(crate) mod cube_runtime {
    pub(crate) fn idle_backoff_requested() -> bool {
        false
    }
}
