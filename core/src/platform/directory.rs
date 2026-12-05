//! The p67 directory stream begins with an owned VFS file descriptor.

use super::{fs_read, SYMBOLS};
use chaos_sdk::{
    DirectoryEntry, DIRECTORY_NAME_BYTES, DIRECTORY_PAGE_SIZE, ENTRY_DIRECTORY, ENTRY_FILE,
    ENTRY_OTHER, INVALID,
};
use core::mem;

const IO_ERROR: i32 = -5;
const RECORD_BYTES: usize = 98;

/// Stable read-only adapter for mounted pages. No activation context escapes.
pub(crate) unsafe extern "C" fn read_page_directory(
    offset: u32,
    rows: *mut DirectoryEntry,
    capacity: u32,
) -> i32 {
    if rows.is_null() || !rows.is_aligned() || capacity == 0 || capacity as usize > DIRECTORY_PAGE_SIZE {
        return INVALID;
    }
    let rows = unsafe { core::slice::from_raw_parts_mut(rows, capacity as usize) };
    match read_data_directory(offset, rows) {
        Ok(count) if count <= rows.len() => count as i32,
        Err(status) if status < 0 => status,
        _ => INVALID,
    }
}

pub(crate) fn read_data_directory(
    mut offset: u32,
    rows: &mut [DirectoryEntry],
) -> Result<usize, i32> {
    let mut written=0;
    visit_directory(b"/data\0",usize::MAX,|entry| {
        if offset!=0 {offset-=1;return true;}
        if written==rows.len() {return false;}
        rows[written]=*entry;written+=1;
        written<rows.len()
    })?;
    Ok(written)
}

/// Internal bounded directory traversal. SDK scope remains /data; only the
/// Core plugin manager supplies the fixed plugin root. No allocation or shell.
pub(crate) fn visit_directory(path:&[u8],limit:usize,
    mut visit:impl FnMut(&DirectoryEntry)->bool)->Result<(),i32> {
    type OpenDirectory = unsafe extern "C" fn(*const u8) -> *mut i32;
    type CloseDirectory = unsafe extern "C" fn(*mut i32) -> i32;
    let open: OpenDirectory = unsafe { mem::transmute(SYMBOLS.nuttx_opendir) };
    let close: CloseDirectory = unsafe { mem::transmute(SYMBOLS.nuttx_closedir) };
    if path.last()!=Some(&0) {return Err(-22);}
    let directory = unsafe { open(path.as_ptr()) };
    if directory.is_null() {
        let errno:unsafe extern "C" fn()->*const i32=unsafe {mem::transmute(SYMBOLS.nuttx_errno_location)};
        return Err(unsafe {-errno().read().abs()});
    }
    let fd = unsafe { directory.read() };
    let mut seen = 0;
    let result = loop {
        // Read the same fixed-size record as the firmware's readdir into
        // initialized caller storage. A short record cannot yield a name.
        let mut raw = [0u8; RECORD_BYTES];
        let count = unsafe { fs_read(fd, raw.as_mut_ptr().cast(), RECORD_BYTES as u32) };
        if count == 0 {
            break Ok(());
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
        entry.kind = match raw[0] {
            4 => ENTRY_DIRECTORY,
            8 => ENTRY_FILE,
            _ => ENTRY_OTHER,
        };
        seen+=1;
        if seen>limit {break Err(-28);}
        if !visit(&entry) {break Ok(());}
    };
    if unsafe { close(directory) } == 0 {
        result
    } else {
        Err(IO_ERROR)
    }
}
