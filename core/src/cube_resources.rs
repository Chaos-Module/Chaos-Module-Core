//! Deploy the approved resource tree before the native constructor runs.

use super::{close, create_stage, open, publish_status, verify_file, Artifact, READ};
use crate::{io, platform};
use chaos_sdk::ENTRY_DIRECTORY;
use platform::directory::{
    directory_exists, ensure_directory, first_directory_entry, remove_empty_directory,
};
use platform::native_modules::{missing_file, rename_path, unlink_if_present};

// A 31-byte ID, the longest private suffix and a 128-byte ZIP path fit here.
const PATH_BYTES: usize = 192;
const MAX_DEPTH: usize = 8;

pub(super) struct ResourcePlan {
    pub(super) live: &'static [u8],
    pub(super) stage: &'static [u8],
    pub(super) previous: &'static [u8],
    pub(super) trial: &'static [u8],
    pub(super) trial_stage: &'static [u8],
    pub(super) entries: &'static [ResourceEntry],
}

pub(super) struct ResourceEntry {
    pub(super) path: &'static [u8],
    pub(super) source: Option<ResourceSource>,
}

pub(super) struct ResourceSource {
    pub(super) offset: usize,
    pub(super) artifact: Artifact,
}

impl ResourcePlan {
    pub(super) fn prepare(&self, archive: &[u8]) -> bool {
        if !self.rollback() || !self.stage_tree(archive) {
            return false;
        }
        let Some(previous) = directory_exists(self.live) else {
            return false;
        };
        if !previous && self.entries.is_empty() {
            return true;
        }
        // The marker is published before either rename. After a reset, the
        // next enable can reverse an interrupted swap without running code.
        let status = if previous { b"1" } else { b"0" };
        let swapped = publish_status(self.trial_stage, self.trial, status)
            && (!previous || rename_path(self.live, self.previous))
            && (self.entries.is_empty() || rename_path(self.stage, self.live));
        if !swapped {
            self.rollback();
        }
        swapped
    }

    pub(super) fn rollback(&self) -> bool {
        match self.trial_state() {
            Ok(Some(false)) => {
                if !remove_tree(self.live) {
                    return false;
                }
            }
            Ok(Some(true)) => match directory_exists(self.previous) {
                Some(true) => {
                    if !remove_tree(self.live) || !rename_path(self.previous, self.live) {
                        return false;
                    }
                }
                Some(false) => {} // Old tree is still live or already restored.
                None => return false,
            },
            Ok(None) => {}
            Err(()) => return false,
        }
        self.commit() && remove_tree(self.stage)
    }

    pub(super) fn commit(&self) -> bool {
        unlink_if_present(self.trial)
            && unlink_if_present(self.trial_stage)
            && remove_tree(self.previous)
    }

    pub(super) fn remove(&self, data: &[u8]) -> bool {
        match directory_exists(b"/data/cube\0").and_then(|exists| {
            if exists {
                directory_exists(data)
            } else {
                Some(false)
            }
        }) {
            Some(true) => remove_tree(self.live) && remove_tree(self.stage) && self.commit(),
            Some(false) => true,
            None => false,
        }
    }

    fn trial_state(&self) -> Result<Option<bool>, ()> {
        let fd = open(self.trial, READ);
        if fd < 0 {
            return if missing_file(fd) { Ok(None) } else { Err(()) };
        }
        let mut data = [0u8; 2];
        let count = unsafe { platform::fs_read(fd, data.as_mut_ptr().cast(), 2) };
        if close(fd).is_err() || count != 1 {
            return Err(());
        }
        match data[0] {
            b'0' => Ok(Some(false)),
            b'1' => Ok(Some(true)),
            _ => Err(()),
        }
    }

    fn stage_tree(&self, archive: &[u8]) -> bool {
        if self.entries.is_empty() {
            return true;
        }
        let fd = open(archive, READ);
        if fd < 0 {
            return false;
        }
        let mut reader = ArchiveReader { fd, offset: 0 };
        let staged = self.entries.iter().all(|entry| match &entry.source {
            Some(source) => reader.stage_file(entry.path, source),
            None => ensure_directory(entry.path),
        });
        let complete = close(fd).is_ok() && staged;
        if !complete {
            remove_tree(self.stage);
        }
        complete
    }
}

struct ArchiveReader {
    fd: i32,
    offset: usize,
}

impl ArchiveReader {
    fn stage_file(&mut self, path: &[u8], source: &ResourceSource) -> bool {
        if !self.consume(source.offset, None) {
            return false;
        }
        let Ok(fd) = create_stage(path) else {
            return false;
        };
        let written = self.consume(source.offset + source.artifact.size, Some(fd));
        close(fd).is_ok() && written && verify_file(path, &source.artifact, None).is_ok()
    }

    fn consume(&mut self, end: usize, output: Option<i32>) -> bool {
        if end < self.offset {
            return false;
        }
        // On 043 the archive has already passed its complete hash. Seek over
        // non-resource spans, especially the keyboard image before its license.
        // Filesystem errors still fail closed and trigger the normal rollback.
        #[cfg(chaos_application_service)]
        if output.is_none() && end != self.offset {
            if !unsafe { platform::p67_display::seek(self.fd, end as u32) } {
                return false;
            }
            self.offset = end;
            return true;
        }
        #[cfg(all(chaos_application_service, feature = "signed-updates"))]
        let mut buffer = [0u8; 2048];
        #[cfg(not(all(chaos_application_service, feature = "signed-updates")))]
        let mut buffer = [0u8; 512];
        while self.offset < end {
            let length = buffer.len().min(end - self.offset);
            let count =
                unsafe { platform::fs_read(self.fd, buffer.as_mut_ptr().cast(), length as u32) };
            if count <= 0 || count as usize > length {
                return false;
            }
            let count = count as usize;
            if let Some(fd) = output {
                if !unsafe { io::fs_write_all(fd, &buffer[..count]) } {
                    return false;
                }
            }
            #[cfg(chaos_application_service)]
            if (self.offset + count) / 32768 != self.offset / 32768 && self.offset + count < end {
                platform::native_modules::delay(1_000);
            }
            self.offset += count;
        }
        true
    }
}

fn remove_tree(root: &[u8]) -> bool {
    let mut path = [0; PATH_BYTES];
    path[..root.len()].copy_from_slice(root);
    remove_tree_at(&mut path, root.len() - 1, MAX_DEPTH)
}

fn remove_tree_at(path: &mut [u8; PATH_BYTES], end: usize, depth: usize) -> bool {
    // Reopen after each removal to avoid skipping children on filesystems
    // whose cursor shifts after a directory entry is deleted.
    loop {
        let entry = match first_directory_entry(&path[..=end]) {
            Ok(Some(entry)) => entry,
            Ok(None) => return remove_empty_directory(&path[..=end]),
            Err(-2) => return true,
            Err(_) => return false,
        };
        let Some(name) = entry.name_bytes() else {
            return false;
        };
        let child = end + 1 + name.len();
        if name.is_empty() || depth == 0 || child >= path.len() {
            return false;
        }
        path[end] = b'/';
        path[end + 1..child].copy_from_slice(name);
        path[child] = 0;
        let removed = if entry.kind == ENTRY_DIRECTORY {
            remove_tree_at(path, child, depth - 1)
        } else {
            unlink_if_present(&path[..=child])
        };
        path[end] = 0;
        if !removed {
            return false;
        }
    }
}
