//! The transport owns one partial upload. Only the Cube worker can publish it.
use super::{access, protocol::*, Output};
use crate::{
    connect::Error,
    cube_intake as cube,
    platform::{self, native_modules as fs, p67_storage::File},
};
use core::sync::atomic::{AtomicU32, Ordering::*};
use sha2::{Digest, Sha256};
const FILE: &[u8] = b"/data/chaos/connect/incoming.cube\0";
const READY: u32 = 1 << 24;
const RUNNING: u32 = 1 << 25;
const FINISHED: u32 = 1 << 26;
static JOB: AtomicU32 = AtomicU32::new(0);
static RESULT_CODE: AtomicU32 = AtomicU32::new(0);

pub struct Upload {
    file: File,
    index: usize,
    right: u16,
    len: u32,
    digest: [u8; 32],
    offset: u32,
    hash: Sha256,
}
#[derive(Default)]
pub struct Transfer {
    upload: Option<Upload>,
    ticket: u32,
}
impl Transfer {
    pub fn reset(&mut self) {
        if self.upload.take().is_some() {
            fs::unlink_if_present(FILE);
        }
        if self.ticket != 0
            && JOB
                .compare_exchange(self.ticket | READY, 0, AcqRel, Acquire)
                .is_ok()
        {
            fs::unlink_if_present(FILE);
        }
        self.ticket = 0;
    }
    pub fn handle(
        &mut self,
        op: u8,
        data: &[u8],
        slot: usize,
        mask: u16,
        chunk: usize,
        out: &mut Output,
    ) -> Result<(), Error> {
        match (op, data) {
            (CATALOG, [i]) => cube::plugin_catalog(*i as usize, out),
            (STATES, []) => {
                for i in 0..cube::COUNT {
                    out.byte(cube::plugin_state(i)?)?;
                }
                Ok(())
            }
            (SWITCH, [i, v]) if *v <= 1 => {
                let i = *i as usize;
                let ok = if *v == 1 {
                    cube::request_watch_start(i)
                } else {
                    cube::request_watch_stop(i)
                };
                if !ok {
                    return Err(Error::Busy);
                }
                Ok(())
            }
            (REMOVE, [i]) => {
                if !cube::request_watch_remove(*i as usize) {
                    return Err(Error::Busy);
                }
                Ok(())
            }
            (BEGIN, [i, mode, rest @ ..]) if rest.len() == 36 && *mode <= 1 => {
                if JOB.load(Acquire) & (RUNNING | READY) != 0 || self.upload.is_some() {
                    return Err(Error::Busy);
                }
                let right = if *mode == 1 { UPDATE } else { INSTALL };
                check(mask, right)?;
                let len = u32::from_le_bytes(rest[..4].try_into().unwrap());
                let digest = rest[4..].try_into().unwrap();
                cube::plugin_accept(*i as usize, right == UPDATE, len, &digest)?;
                if !fs::unlink_if_present(FILE) {
                    return Err(Error::Io);
                }
                let file = File::open(
                    FILE,
                    platform::O_WRONLY | platform::O_CREAT | platform::O_TRUNC,
                )
                .map_err(|_| Error::Io)?;
                self.upload = Some(Upload {
                    file,
                    index: *i as usize,
                    right,
                    len,
                    digest,
                    offset: 0,
                    hash: Sha256::new(),
                });
                self.ticket = 0;
                Ok(())
            }
            (WRITE, d) if d.len() > 4 && d.len() <= chunk + 4 => {
                let u = self.upload.as_mut().ok_or(Error::Sequence)?;
                check(mask, u.right)?;
                if d[..4] != u.offset.to_le_bytes() || d.len() - 4 > (u.len - u.offset) as usize {
                    return Err(Error::Sequence);
                }
                if !unsafe { crate::io::fs_write_all(u.file.0, &d[4..]) } {
                    self.reset();
                    return Err(Error::Io);
                }
                u.hash.update(&d[4..]);
                u.offset += (d.len() - 4) as u32;
                out.u32(u.offset)
            }
            (COMMIT, []) => {
                let u = self.upload.take().ok_or(Error::Sequence)?;
                let result = (|| {
                    check(mask, u.right)?;
                    if u.len != u.offset || u.hash.finalize()[..] != u.digest {
                        return Err(Error::Crc);
                    }
                    u.file.sync_close().map_err(|_| Error::Io)?;
                    cube::plugin_accept(u.index, u.right == UPDATE, u.len, &u.digest)?;
                    self.ticket =
                        (u.index as u32 + 1) | ((slot as u32) << 8) | ((u.right as u32) << 12);
                    JOB.store(self.ticket | READY, Release);
                    cube::connect_published(crate::connect::Mailbox::Incoming(u.index));
                    Ok(())
                })();
                if result.is_err() {
                    fs::unlink_if_present(FILE);
                }
                result
            }
            (PROGRESS, []) if self.ticket != 0 => {
                let job = JOB.load(Acquire);
                if job != self.ticket | FINISHED {
                    return out.byte(0);
                }
                out.byte(RESULT_CODE.load(Acquire) as u8)
            }
            (ABORT, []) => {
                self.reset();
                Ok(())
            }
            _ => Err(Error::Bad),
        }
    }
}
/// Claim once on the Cube worker, after rechecking the current user decision.
pub fn run(index: usize, deliver: impl FnOnce(i32, bool) -> u8) {
    let job = JOB.load(Acquire);
    if job & READY == 0 || job & 255 != index as u32 + 1 {
        return;
    }
    let ticket = job ^ READY;
    if JOB
        .compare_exchange(job, ticket | RUNNING, AcqRel, Acquire)
        .is_err()
    {
        return;
    }
    let need = (ticket >> 12) as u16;
    let slot = ((ticket >> 8) & 15) as usize;
    let code = if !access::allowed(slot, need | DEVICE | LIST | LIVE) || !cube::modules_allowed() {
        3
    } else if let Ok(f) = File::open(FILE, platform::O_RDONLY) {
        let fd = f.0;
        core::mem::forget(f);
        deliver(fd, need == UPDATE)
    } else {
        9
    };
    fs::unlink_if_present(FILE);
    RESULT_CODE.store(code as u32, Release);
    JOB.store(ticket | FINISHED, Release);
}
