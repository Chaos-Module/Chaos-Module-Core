//! The p67 directory stream begins with an owned VFS file descriptor.

use super::{fs_close, fs_open, fs_read, SYMBOLS};
use crate::generated_symbols::FS_O_NOFOLLOW;
use chaos_sdk::{
    valid_data_relative_path, DirectoryEntry, DATA_RELATIVE_PATH_BYTES, DIRECTORY_NAME_BYTES,
    DIRECTORY_PAGE_SIZE, ENTRY_DIRECTORY, ENTRY_FILE, ENTRY_OTHER, INVALID,
};
use core::mem;
#[cfg(all(feature = "cube-intake", not(chaos_lvgl8), any(chaos_scoped_files, chaos_surface_services)))]
use super::p67_storage::File;

const IO_ERROR: i32 = -5;
const RECORD_BYTES: usize = 98;
// Both verified opendir implementations use these VFS flags for directory FDs.
const OPEN_DIRECTORY: i32 = 0xC01 | FS_O_NOFOLLOW;
const DATA_ROOT: &[u8] = b"/data";

#[cfg(feature = "cube-intake")]
pub(crate) fn ensure_directory(path: &[u8]) -> bool {
    use super::native_modules::missing_file;

    let mut fd = unsafe { fs_open(path.as_ptr(), OPEN_DIRECTORY, 0) };
    if missing_file(fd) {
        type Mkdir = unsafe extern "C" fn(*const u8, u32) -> i32;
        let mkdir: Mkdir = unsafe { mem::transmute(SYMBOLS.nuttx_mkdir) };
        // Reopen even if mkdir races with another owner. Only a directory at
        // this exact path can satisfy the postcondition.
        unsafe { mkdir(path.as_ptr(), 0o700) };
        fd = unsafe { fs_open(path.as_ptr(), OPEN_DIRECTORY, 0) };
    }
    fd >= 0 && unsafe { fs_close(fd) == 0 }
}

#[cfg(feature = "cube-intake")]
pub(crate) fn directory_exists(path: &[u8]) -> Option<bool> {
    let fd = unsafe { fs_open(path.as_ptr(), OPEN_DIRECTORY, 0) };
    if fd >= 0 {
        (unsafe { fs_close(fd) } == 0).then_some(true)
    } else {
        super::native_modules::missing_file(fd).then_some(false)
    }
}

/// Read a bounded batch, closing the stream before any migration rename.
#[cfg(feature = "cube-intake")]
pub(crate) fn legacy_chaos_entries(offset: u32, rows: &mut [DirectoryEntry]) -> Result<usize, i32> {
    let fd = unsafe { fs_open(b"/data/chaos\0".as_ptr(), OPEN_DIRECTORY, 0) };
    if fd < 0 { return Err(IO_ERROR); }
    let result = read_entries(fd, offset, rows);
    if unsafe { fs_close(fd) } == 0 { result } else { Err(IO_ERROR) }
}

#[cfg(feature = "cube-intake")]
pub(crate) fn first_directory_entry(path: &[u8]) -> Result<Option<DirectoryEntry>, i32> {
    let fd = unsafe { fs_open(path.as_ptr(), OPEN_DIRECTORY, 0) };
    if fd < 0 {
        return Err(if super::native_modules::missing_file(fd) { -2 } else { IO_ERROR });
    }
    let mut row = [DirectoryEntry::EMPTY];
    let result = read_entries(fd, 0, &mut row).map(|count| (count == 1).then_some(row[0]));
    if unsafe { fs_close(fd) } == 0 { result } else { Err(IO_ERROR) }
}

#[cfg(feature = "cube-intake")]
pub(crate) fn remove_empty_directory(path: &[u8]) -> bool {
    type Rmdir = unsafe extern "C" fn(*const u8) -> i32;
    let rmdir: Rmdir = unsafe { mem::transmute(SYMBOLS.nuttx_rmdir) };
    let result = unsafe { rmdir(path.as_ptr()) };
    result == 0 || super::native_modules::missing_file(result)
}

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
    directory_result(read_data_directory(offset, rows), rows.len())
}

pub(crate) unsafe extern "C" fn read_page_directory_at(
    path: *const u8,
    length: u32,
    offset: u32,
    rows: *mut DirectoryEntry,
    capacity: u32,
) -> i32 {
    if path.is_null() || length == 0 || length as usize > DATA_RELATIVE_PATH_BYTES
        || rows.is_null() || !rows.is_aligned() || capacity == 0 || capacity as usize > DIRECTORY_PAGE_SIZE
    {
        return INVALID;
    }
    let path = unsafe { core::slice::from_raw_parts(path, length as usize) };
    if !valid_data_relative_path(path) {
        return INVALID;
    }
    let rows = unsafe { core::slice::from_raw_parts_mut(rows, capacity as usize) };
    directory_result(read_subdirectory(path, offset, rows), rows.len())
}

fn directory_result(result: Result<usize, i32>, capacity: usize) -> i32 {
    match result {
        Ok(count) if count <= capacity => count as i32,
        Err(status) if status < 0 => status,
        _ => INVALID,
    }
}

pub(crate) fn read_data_directory(
    offset: u32,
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
    let result = read_entries(unsafe { directory.read() }, offset, rows);
    if unsafe { close(directory) } == 0 {
        result
    } else {
        Err(IO_ERROR)
    }
}

fn read_subdirectory(path: &[u8], offset: u32, rows: &mut [DirectoryEntry]) -> Result<usize, i32> {
    let (fd, _, _) = open_data_directory(path)?;
    let result = read_entries(fd, offset, rows);
    if unsafe { fs_close(fd) } == 0 {
        result
    } else {
        Err(IO_ERROR)
    }
}

#[cfg(feature = "cube-intake")]
pub(crate) fn read_cube_directory(path: &[u8], offset: u32, rows: &mut [DirectoryEntry]) -> i32 {
    if !path.is_empty() && !valid_data_relative_path(path) {
        return INVALID;
    }
    directory_result(read_subdirectory(path, offset, rows), rows.len())
}

#[cfg(feature = "cube-intake")]
pub(crate) fn read_cube_preview(path: &[u8], bytes: &mut [u8]) -> Result<usize, i32> {
    read_cube_at(path, 0, bytes)
}

#[cfg(feature = "cube-intake")]
pub(crate) fn read_cube_at(path: &[u8], offset: u32, bytes: &mut [u8]) -> Result<usize, i32> {
    if offset > 1024 * 1024 { return Err(-27); }
    let fd = open_cube_file(path)?;
    // A bounded read/skip works on both audited VFS ABIs without assuming a
    // 32/64-bit off_t layout. No whole-file allocation for paginated viewers.
    let mut scratch = [0u8;512];
    let mut skip = offset;
    let result = (|| {
        while skip > 0 {
            let capacity = (skip as usize).min(scratch.len());
            let count = unsafe { fs_read(fd,scratch.as_mut_ptr().cast(),capacity as u32) };
            if count == 0 { return Ok(0); }
            if count < 0 || count as usize > capacity { return Err(IO_ERROR); }
            skip -= count as u32;
        }
        let mut length=0;
        while length < bytes.len() {
            let next=&mut bytes[length..];
            let count=unsafe {fs_read(fd,next.as_mut_ptr().cast(),next.len() as u32)};
            if count==0 {break;}
            if count<0 || count as usize>next.len() {return Err(IO_ERROR);}
            length+=count as usize;
        }
        Ok(length)
    })();
    if unsafe {fs_close(fd)}==0 {result} else {Err(IO_ERROR)}
}

#[cfg(feature = "cube-intake")]
fn cube_file_path(path: &[u8]) -> Result<[u8;DATA_RELATIVE_PATH_BYTES+7],i32> {
    if !valid_data_relative_path(path) {
        return Err(INVALID);
    }
    let (parent, name) = match path.iter().rposition(|&byte| byte == b'/') {
        Some(index) => (&path[..index], &path[index + 1..]),
        None => (&[][..], path),
    };
    let (directory, mut absolute, end) = open_data_directory(parent)?;
    let found = contains_file(directory, name);
    if unsafe { fs_close(directory) } != 0 {
        return Err(IO_ERROR);
    }
    if !found? {
        return Err(-2);
    }

    absolute[end] = b'/';
    absolute[end + 1..end + 1 + name.len()].copy_from_slice(name);
    Ok(absolute)
}

#[cfg(feature = "cube-intake")]
fn open_cube_file(path:&[u8])->Result<i32,i32> {
    let absolute=cube_file_path(path)?;
    let fd = unsafe { fs_open(absolute.as_ptr(), super::O_RDONLY | FS_O_NOFOLLOW, 0) };
    if fd < 0 {
        return Err(IO_ERROR);
    }
    Ok(fd)
}

#[cfg(feature = "cube-intake")]
pub(crate) fn remove_cube_file(path:&[u8])->Result<(),i32> {
    let absolute=cube_file_path(path)?;
    // Recheck the final component without following symlinks immediately
    // before unlink. Never recurse and never treat a directory as a file.
    let fd=open_cube_file(path)?;
    if unsafe {fs_close(fd)}!=0 {return Err(IO_ERROR);}
    let unlink:unsafe extern "C" fn(*const u8)->i32=unsafe {mem::transmute(SYMBOLS.nuttx_unlink)};
    if unsafe {unlink(absolute.as_ptr())}==0 {Ok(())} else {Err(IO_ERROR)}
}

#[cfg(feature = "cube-intake")]
fn contains_file(fd: i32, name: &[u8]) -> Result<bool, i32> {
    find_entry(fd, name).map(|entry| entry == Some(ENTRY_FILE))
}

#[cfg(feature = "cube-intake")]
fn find_entry(fd: i32, name: &[u8]) -> Result<Option<u8>, i32> {
    let mut entry = DirectoryEntry::EMPTY;
    for _ in 0..4096 {
        if read_entries(fd, 0, core::slice::from_mut(&mut entry))? == 0 {
            return Ok(None);
        }
        if entry.name_bytes() == Some(name) {
            return Ok(Some(entry.kind));
        }
    }
    Err(-28)
}

#[cfg(feature = "cube-intake")]
pub(crate) fn can_remove_cube_entry(path: &[u8], kind: u8) -> bool {
    matches!(kind, ENTRY_FILE | ENTRY_DIRECTORY) && mutable_cube_path(path)
}

#[cfg(feature = "cube-intake")]
fn mutable_cube_path(path: &[u8]) -> bool {
    valid_data_relative_path(path)
        && !matches!(path.split(|&byte| byte == b'/').next(), Some(b"chaos" | b"cube" | b"rc.d"))
}

#[cfg(feature = "cube-intake")]
pub(crate) fn can_create_cube_directory(parent: &[u8]) -> bool {
    parent.is_empty() || (parent.len() + 2 <= DATA_RELATIVE_PATH_BYTES && mutable_cube_path(parent))
}

#[cfg(feature = "cube-intake")]
pub(crate) fn create_cube_directory(path: &[u8]) -> i32 {
    if !mutable_cube_path(path) {
        return -13;
    }
    let (parent, name) = parent_and_name(path);
    let (directory, mut absolute, end) = match open_data_directory(parent) {
        Ok(entry) => entry,
        Err(error) => return error,
    };
    absolute[end] = b'/';
    absolute[end + 1..end + 1 + name.len()].copy_from_slice(name);
    let mkdir: unsafe extern "C" fn(*const u8, u32) -> i32 = unsafe { mem::transmute(SYMBOLS.nuttx_mkdir) };
    let result = operation_status(unsafe { mkdir(absolute.as_ptr(), 0o700) });
    unsafe { fs_close(directory); }
    result
}

#[cfg(feature = "cube-intake")]
pub(crate) fn remove_cube_entry(path: &[u8], kind: u8) -> i32 {
    if !can_remove_cube_entry(path, kind) {
        return -13;
    }
    let (parent, name) = parent_and_name(path);
    let (directory, mut absolute, end) = match open_data_directory(parent) {
        Ok(entry) => entry,
        Err(error) => return error,
    };
    let result = match find_entry(directory, name) {
        Ok(Some(actual)) if actual == kind => {
            absolute[end] = b'/';
            absolute[end + 1..end + 1 + name.len()].copy_from_slice(name);
            let address = if kind == ENTRY_DIRECTORY { SYMBOLS.nuttx_rmdir } else { SYMBOLS.nuttx_unlink };
            let remove: unsafe extern "C" fn(*const u8) -> i32 = unsafe { mem::transmute(address) };
            operation_status(unsafe { remove(absolute.as_ptr()) })
        }
        Ok(Some(_)) => -116, // The selected directory entry changed.
        Ok(None) => -2,
        Err(error) => error,
    };
    unsafe { fs_close(directory); }
    // The syscall's success is authoritative even if closing the scan fails.
    result
}

#[cfg(feature = "cube-intake")]
fn parent_and_name(path: &[u8]) -> (&[u8], &[u8]) {
    match path.iter().rposition(|&byte| byte == b'/') {
        Some(index) => (&path[..index], &path[index + 1..]),
        None => (&[], path),
    }
}

#[cfg(feature = "cube-intake")]
fn operation_status(result: i32) -> i32 {
    if result != -1 {
        return result;
    }
    let errno: unsafe extern "C" fn() -> *const i32 = unsafe { mem::transmute(SYMBOLS.nuttx_errno_location) };
    match unsafe { errno().read() } {
        error @ 1..=4095 => -error,
        _ => IO_ERROR,
    }
}

pub(crate) fn open_data_directory(
    path: &[u8],
) -> Result<(i32, [u8; DATA_RELATIVE_PATH_BYTES + 7], usize), i32> {
    open_data_directory_status(path, false)
}

/// Resolve a relative `/data` path after checking every parent directory with
/// `O_NOFOLLOW`. This is shared by the authenticated ChaosConnect file reader
/// and never accepts an absolute or traversal component.
#[cfg(all(feature = "cube-intake", any(chaos_scoped_files, chaos_surface_services)))]
pub(crate) fn data_file_path(path: &[u8]) -> Result<[u8; DATA_RELATIVE_PATH_BYTES + 7], i32> {
    if path.is_empty() || !valid_data_relative_path(path) {
        return Err(INVALID);
    }
    let (parent, name) = match path.iter().rposition(|&byte| byte == b'/') {
        Some(index) => (&path[..index], &path[index + 1..]),
        None => (&[][..], path),
    };
    if name.is_empty() {
        return Err(INVALID);
    }
    let (fd, mut absolute, end) = open_data_directory(parent)?;
    if unsafe { fs_close(fd) } != 0 {
        return Err(IO_ERROR);
    }
    absolute[end] = b'/';
    absolute[end + 1..end + 1 + name.len()].copy_from_slice(name);
    Ok(absolute)
}

#[cfg(all(feature = "cube-intake", any(chaos_scoped_files, chaos_surface_services)))]
pub(crate) fn open_data_file(path: &[u8], flags: i32) -> Result<File, i32> {
    let absolute = data_file_path(path)?;
    File::open(&absolute, flags)
}

pub(crate) fn open_data_directory_status(path: &[u8], distinguish_missing: bool)
    -> Result<(i32, [u8; DATA_RELATIVE_PATH_BYTES + 7], usize), i32> {
    // Pairing material is never part of a file browser or remote file grant.
    if path.eq_ignore_ascii_case(b"chaos/connect")
        || path.get(..14).is_some_and(|p| p.eq_ignore_ascii_case(b"chaos/connect/")) {
        return Err(-13);
    }
    let mut absolute = [0; DATA_RELATIVE_PATH_BYTES + 7];
    absolute[..DATA_ROOT.len()].copy_from_slice(DATA_ROOT);
    let mut end = DATA_ROOT.len();
    // Each prefix must resolve to a real directory. The audited NuttX
    // O_NOFOLLOW flag checks the last component of each open.
    let mut components = path
        .split(|&byte| byte == b'/')
        .filter(|part| !part.is_empty());
    loop {
        let fd = unsafe { fs_open(absolute.as_ptr(), OPEN_DIRECTORY, 0) };
        if fd < 0 {
            #[cfg(feature = "cube-intake")]
            if distinguish_missing && super::native_modules::missing_file(fd) { return Err(-2); }
            let _ = distinguish_missing;
            return Err(IO_ERROR);
        }
        let Some(component) = components.next() else {
            return Ok((fd, absolute, end));
        };
        if unsafe { fs_close(fd) } != 0 {
            return Err(IO_ERROR);
        }
        absolute[end] = b'/';
        end += 1;
        absolute[end..end + component.len()].copy_from_slice(component);
        end += component.len();
    }
}

pub(crate) fn read_entries(fd: i32, mut offset: u32, rows: &mut [DirectoryEntry]) -> Result<usize, i32> {
    let mut written = 0;
    loop {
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
    }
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

#[cfg(any(chaos_scoped_files, chaos_n67_scoped_files))]
pub(crate) fn scoped_next(path: &[u8], offset: u32, row: &mut DirectoryEntry) -> Result<Option<u32>, i32> {
    let (fd, mut absolute, end) = open_data_directory_status(path, true)?;
    let result = read_entries(fd, offset, core::slice::from_mut(row));
    if unsafe { fs_close(fd) } != 0 { return Err(IO_ERROR); }
    if result? == 0 { return Ok(None); }
    if row.kind != ENTRY_FILE { return Ok(Some(0)); }
    let name = row.name_bytes().ok_or(INVALID)?;
    if !chaos_sdk::valid_directory_component(name) || end + name.len() + 2 > absolute.len() {
        return Err(INVALID);
    }
    absolute[end] = b'/';
    absolute[end+1..end+1+name.len()].copy_from_slice(name);
    let path = &absolute[..end+2+name.len()];
    #[cfg(not(chaos_lvgl8))]
    {
        let file = super::p67_storage::File::open(path, super::O_RDONLY)?;
        Ok(Some(file.seek(0, 2)? as u32))
    }
    #[cfg(chaos_lvgl8)]
    {
        // N67 has no independently verified seek entry in the recovered
        // symbol table. Measure through the already-bound VFS read path so
        // the cache scanner reports real sizes without introducing a guess.
        let fd = unsafe { fs_open(path.as_ptr(), super::O_RDONLY, 0) };
        if fd < 0 { return Err(IO_ERROR); }
        let mut total = 0u32;
        let mut buffer = [0u8; 2048];
        let result = loop {
            let n = unsafe { fs_read(fd, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
            if n < 0 || n as usize > buffer.len() { break Err(IO_ERROR); }
            if n == 0 { break Ok(Some(total)); }
            total = total.saturating_add(n as u32);
        };
        if unsafe { fs_close(fd) } != 0 { return Err(IO_ERROR); }
        result
    }
}

// Target policy for role 8. The API takes a parent and a verified child,
// so the service cannot remove any of the roots themselves.
#[cfg(any(chaos_scoped_files, chaos_n67_scoped_files))]
pub(crate) fn in_service_scope(path: &[u8]) -> bool {
    [b"cache".as_slice(), b"quickapp/cache", b"log", b"offlinelog"].iter().any(|root| {
        path == *root || path.strip_prefix(*root).is_some_and(|tail| tail.starts_with(b"/"))
    })
}
