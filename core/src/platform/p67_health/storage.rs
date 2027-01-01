//! Bounded I/O for existing fitness databases and replaceable UI views.
use super::codec::{INVALID, MAX_VIEW, STALE};
use crate::platform::{
    self, native_modules as fs,
    p67_storage::{self, File},
};
pub(super) use p67_storage::matches;
pub(super) type Bytes = p67_storage::Buffer<
    {
        if MAX_VIEW > super::codec::MAX_STAGE {
            MAX_VIEW
        } else {
            super::codec::MAX_STAGE
        }
    },
>;
const IO: i32 = -5;
pub(super) fn load(path: &[u8], limit: usize, optional: bool) -> Result<Bytes, i32> {
    p67_storage::load(path, limit, optional)
}
/// Patch one prevalidated u32 on the existing inode. An incomplete write is
/// repaired only when the observed prefix matches what this call just wrote.
pub(super) fn patch(path: &[u8], original: &mut [u8], off: usize, value: u32) -> Result<(), i32> {
    if off > original.len() || original.len() - off < 4 {
        return Err(INVALID);
    }
    let file = File::open(path, platform::O_RDONLY | platform::O_WRONLY)?;
    file.matches(original)?;
    let mut before = [0; 4];
    before.copy_from_slice(&original[off..off + 4]);
    let next = value.to_le_bytes();
    if before == next {
        return Ok(());
    }
    file.seek(off, 0)?;
    let n = unsafe { platform::fs_write(file.0, next.as_ptr().cast(), 4) };
    let done = file.sync_close();
    if !(1..=4).contains(&n) {
        return Err(IO);
    }
    original[off..off + n as usize].copy_from_slice(&next[..n as usize]);
    if n == 4 && done.is_ok() && matches(path, original).is_ok() {
        return Ok(());
    }
    // The caller includes this attempted write in its reverse rollback pass.
    Err(IO)
}

pub(super) struct View<'a> {
    pub path: &'a [u8],
    pub temp: &'a [u8],
    pub original: &'a [u8],
    pub next: &'a [u8],
}
impl Drop for View<'_> {
    fn drop(&mut self) {
        fs::unlink_if_present(self.temp);
    }
}
impl View<'_> {
    fn stage(&self, data: &[u8]) -> Result<(), i32> {
        p67_storage::stage(self.temp, data)
    }
    fn replace(&self, expected: &[u8]) -> Result<(), i32> {
        matches(self.path, expected)?;
        if !fs::rename_path(self.temp, self.path) {
            return Err(IO);
        }
        Ok(())
    }
    fn restore(&self) -> Result<(), i32> {
        if self.original.is_empty() {
            matches(self.path, self.next)?;
            if !fs::unlink_if_present(self.path) {
                return Err(IO);
            }
        } else {
            self.stage(self.original)?;
            self.replace(self.next)?;
        }
        matches(self.path, self.original)
    }
}

/// Both new files must pass a full read-back before either is published.
/// Publish detail first. A mismatched detail is ignored by the native reader.
pub(super) fn pair(
    detail: View<'_>,
    view: View<'_>,
    same_day: impl Fn() -> bool,
) -> Result<(), i32> {
    // A summary-only edit must not rewrite the native timeline. This also
    // handles a valid historical session which has no stage file at all.
    let update_detail = detail.original != detail.next;
    if update_detail {
        detail.stage(detail.next)?;
    }
    view.stage(view.next)?;
    matches(view.path, view.original)?;
    if !same_day() {
        return Err(STALE);
    }
    if update_detail {
        detail.replace(detail.original)?;
    }
    let mut published = false;
    let result = (|| {
        matches(detail.path, detail.next)?;
        if !same_day() {
            return Err(STALE);
        }
        view.replace(view.original)?;
        published = true;
        matches(view.path, view.next)?;
        matches(detail.path, detail.next)?;
        if !same_day() {
            return Err(STALE);
        }
        Ok(())
    })();
    if result.is_err() {
        let a = !published || view.restore().is_ok();
        let b = !update_detail || detail.restore().is_ok();
        if !a || !b {
            return Err(-117);
        }
    }
    result
}

/// V3 keeps the timeline in the history file. Re-check any in-flight native
/// view before and after publishing, and never roll back over a newer writer.
#[cfg(any(chaos_p67_v4, chaos_p65, chaos_n67, test))]
pub(super) fn single(view: View<'_>, ready: impl Fn() -> Result<(), i32>) -> Result<(), i32> {
    view.stage(view.next)?;
    ready()?;
    view.replace(view.original)?;
    let result = matches(view.path, view.next).and_then(|()| ready());
    if result.is_err() && view.restore().is_err() {
        return Err(-117);
    }
    result
}
