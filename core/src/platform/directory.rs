//! The p67 directory stream begins with an owned VFS file descriptor.

use super::{fs_read, SYMBOLS};
use chaos_sdk::{DirectoryEntry, DIRECTORY_NAME_BYTES, ENTRY_DIRECTORY, ENTRY_FILE, ENTRY_OTHER};
use core::mem;

const IO_ERROR: i32 = -5;
const RECORD_BYTES: usize = 98;

pub(crate) fn read_data_directory(
    mut offset: u32,
    rows: &mut [DirectoryEntry],
) -> Result<usize, i32> {
    type OpenDirectory = unsafe extern "C" fn(*const u8) -> *mut i32;
    type CloseDirectory = unsafe extern "C" fn(*mut i32) -> i32;
    let open: OpenDirectory = unsafe { mem::transmute(SYMBOLS.nuttx_opendir) };
    let close: CloseDirectory = unsafe { mem::transmute(SYMBOLS.nuttx_closedir) };
    let directory = unsafe { open(b"/data\0".as_ptr()) };
    if directory.is_null() {
        return Err(IO_ERROR);
    }
    let fd = unsafe { directory.read() };
    let mut written = 0;
    let result = loop {
        if written == rows.len() {
            break Ok(written);
        }
        // Read the same fixed-size record as the firmware's readdir into
        // initialized caller storage. A short record cannot yield a name.
        let mut raw = [0u8; RECORD_BYTES];
        let count = unsafe { fs_read(fd, raw.as_mut_ptr().cast(), RECORD_BYTES as u32) };
        if count == 0 {
            break Ok(written);
        }
        if count != RECORD_BYTES as i32 {
            break Err(IO_ERROR);
        }
        let mut entry = DirectoryEntry::EMPTY;
        entry.name.copy_from_slice(&raw[1..1 + DIRECTORY_NAME_BYTES]);
        let Some(name) = entry.name_bytes() else {
            break Err(IO_ERROR);
        };
        if name == b"." || name == b".." {
            continue;
        }
        if name.contains(&b'/') {
            break Err(IO_ERROR);
        }
        if offset != 0 {
            offset -= 1;
            continue;
        }
        entry.kind = match raw[0] {
            4 => ENTRY_DIRECTORY,
            8 => ENTRY_FILE,
            _ => ENTRY_OTHER,
        };
        rows[written] = entry;
        written += 1;
    };
    if unsafe { close(directory) } == 0 {
        result
    } else {
        Err(IO_ERROR)
    }
}
