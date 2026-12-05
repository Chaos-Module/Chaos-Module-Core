//! Stage reviewed Cube packages and their native images in the Core worker.
//! The allowlist binds the complete archive to the target profile.

use crate::{generated_symbols::FS_O_NOFOLLOW, io, platform};
use platform::native_modules::{delay, missing_file, rename_path, spawn, unlink_if_present};
use sha2::{Digest, Sha256};

const POLL_US: u32 = 1_000_000;
const READ: i32 = platform::O_RDONLY | FS_O_NOFOLLOW;
const WRITE: i32 = platform::O_WRONLY | platform::O_CREAT | platform::O_TRUNC | FS_O_NOFOLLOW;

struct ApprovedPackage {
    inbox: &'static [u8],
    claimed: &'static [u8],
    stage: &'static [u8],
    published: &'static [u8],
    module_stage: &'static [u8],
    module_path: &'static [u8],
    status: &'static [u8],
    status_stage: &'static [u8],
    archive: Artifact,
    module: Artifact,
    module_offset: usize,
}

struct Artifact {
    size: usize,
    digest: [u8; 32],
}

struct CopySpan {
    fd: i32,
    start: usize,
    end: usize,
}

include!(env!("CHAOS_CUBE_APPROVALS"));

#[derive(Clone, Copy)]
enum IntakeError {
    Io,
    Rejected,
}

pub fn start() {
    // The application registration callback runs once on the UI owner. All
    // package IO and hashing are moved to the request worker.
    unsafe { spawn(b"chaos.cube\0", worker) };
}

extern "C" fn worker(_: i32, _: *mut *mut u8) -> i32 {
    loop {
        for package in &APPROVED_PACKAGES {
            process_inbox(package);
        }
        delay(POLL_US);
    }
}

fn claim(package: &ApprovedPackage) -> Option<Result<i32, IntakeError>> {
    let claimed = open(package.claimed, READ);
    if claimed >= 0 {
        return Some(Ok(claimed));
    }
    if !missing_file(claimed) {
        return Some(Err(IntakeError::Io));
    }
    // A sender publishes by renaming its completed upload to the inbox path.
    // A leftover claim from a reset takes priority over the next delivery.
    if !rename_path(package.inbox, package.claimed) {
        let inbox = open(package.inbox, READ);
        if inbox >= 0 {
            unsafe { platform::fs_close(inbox) };
            return Some(Err(IntakeError::Io));
        }
        return if missing_file(inbox) {
            None
        } else {
            Some(Err(IntakeError::Io))
        };
    }
    let fd = open(package.claimed, READ);
    Some(if fd < 0 { Err(IntakeError::Io) } else { Ok(fd) })
}

fn process_inbox(package: &ApprovedPackage) {
    let Some(claim) = claim(package) else {
        return;
    };
    let fd = match claim {
        Ok(fd) => fd,
        Err(_) => {
            publish_status(package, b"io_error\n");
            return;
        }
    };
    if !publish_status(package, b"checking\n") {
        unsafe { platform::fs_close(fd) };
        return;
    }
    let result = stage_package(package, fd);
    let status = match result {
        Ok(()) => b"verified\n".as_slice(),
        Err(IntakeError::Io) => b"io_error\n",
        Err(IntakeError::Rejected) => b"unverified\n",
    };
    if publish_status(package, status) && !matches!(result, Err(IntakeError::Io)) {
        unlink_if_present(package.claimed);
    }
}

fn stage_package(package: &ApprovedPackage, input: i32) -> Result<(), IntakeError> {
    let result = create_stage(package.stage).and_then(|staged| {
        let copy = CopySpan {
            fd: staged,
            start: 0,
            end: package.archive.size,
        };
        let result = verify_bytes(&package.archive, input, Some(copy));
        close(staged).and(result)
    });
    let result = close(input)
        .and(result)
        .and_then(|()| stage_module(package));
    // Publish the digest-named image first. Updating an archive cannot overwrite
    // another version's image, even when the final rename needs retrying.
    if result.is_ok()
        && rename_path(package.module_stage, package.module_path)
        && rename_path(package.stage, package.published)
    {
        return Ok(());
    }
    unlink_if_present(package.stage);
    unlink_if_present(package.module_stage);
    result.and(Err(IntakeError::Io))
}

fn stage_module(package: &ApprovedPackage) -> Result<(), IntakeError> {
    let staged = create_stage(package.module_stage)?;
    let copy = CopySpan {
        fd: staged,
        start: package.module_offset,
        end: package.module_offset + package.module.size,
    };
    let result = verify_stage(package.stage, &package.archive, Some(copy));
    close(staged).and(result)?;
    verify_stage(package.module_stage, &package.module, None)
}

fn create_stage(path: &[u8]) -> Result<i32, IntakeError> {
    if !unlink_if_present(path) {
        return Err(IntakeError::Io);
    }
    let fd = open(path, WRITE);
    if fd < 0 {
        return Err(IntakeError::Io);
    }
    Ok(fd)
}

fn verify_stage(
    path: &[u8],
    artifact: &Artifact,
    copy: Option<CopySpan>,
) -> Result<(), IntakeError> {
    let fd = open(path, READ);
    if fd < 0 {
        return Err(IntakeError::Io);
    }
    let result = verify_bytes(artifact, fd, copy).map_err(|_| IntakeError::Io);
    close(fd).and(result)
}

fn verify_bytes(
    artifact: &Artifact,
    input: i32,
    copy: Option<CopySpan>,
) -> Result<(), IntakeError> {
    let mut digest = Sha256::new();
    let mut bytes = [0u8; 512];
    let mut received = 0;
    loop {
        let count =
            unsafe { platform::fs_read(input, bytes.as_mut_ptr().cast(), bytes.len() as u32) };
        if count == 0 {
            break;
        }
        if count < 0 || count as usize > bytes.len() {
            return Err(IntakeError::Io);
        }
        let next = received + count as usize;
        if next > artifact.size {
            return Err(IntakeError::Rejected);
        }
        let chunk = &bytes[..count as usize];
        digest.update(chunk);
        if let Some(span) = &copy {
            let start = span.start.max(received);
            let end = span.end.min(next);
            if start < end
                && !unsafe { io::fs_write_all(span.fd, &chunk[start - received..end - received]) }
            {
                return Err(IntakeError::Io);
            }
        }
        received = next;
    }
    let calculated: [u8; 32] = digest.finalize().into();
    if received != artifact.size || calculated != artifact.digest {
        return Err(IntakeError::Rejected);
    }
    Ok(())
}

fn publish_status(package: &ApprovedPackage, message: &[u8]) -> bool {
    if !unlink_if_present(package.status_stage) {
        return false;
    }
    let fd = open(package.status_stage, WRITE);
    if fd < 0 {
        return false;
    }
    let wrote = unsafe { io::fs_write_all(fd, message) };
    close(fd).is_ok() && wrote && rename_path(package.status_stage, package.status)
}

fn open(path: &[u8], flags: i32) -> i32 {
    unsafe { platform::fs_open(path.as_ptr(), flags, 0o600) }
}

fn close(fd: i32) -> Result<(), IntakeError> {
    if unsafe { platform::fs_close(fd) } == 0 {
        Ok(())
    } else {
        Err(IntakeError::Io)
    }
}
