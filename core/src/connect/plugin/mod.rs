//! Signed plugin operations never enter the Android command dispatcher.
pub(crate) mod access;
mod carrier;
pub(crate) mod cubes;
pub(crate) mod protocol;
pub(crate) mod settings;
use super::{wire::Request, Error};
use crate::{cube_intake as cube, generated_identity as identity};
use core::sync::atomic::Ordering::*;
use protocol::*;
pub(crate) use carrier::start;

pub(crate) fn online() -> bool {
    super::transport::enabled() && access::ONLINE.load(Acquire) != 0
}

pub(crate) struct Output<'a> {
    data: &'a mut [u8],
    used: usize,
}
impl Output<'_> {
    pub(crate) fn bytes(&mut self, b: &[u8]) -> Result<(), Error> {
        let end = self.used + b.len();
        self.data
            .get_mut(self.used..end)
            .ok_or(Error::TooLarge)?
            .copy_from_slice(b);
        self.used = end;
        Ok(())
    }
    pub(crate) fn byte(&mut self, b: u8) -> Result<(), Error> {
        self.bytes(&[b])
    }
    pub(crate) fn u16(&mut self, v: u16) -> Result<(), Error> {
        self.bytes(&v.to_le_bytes())
    }
    pub(crate) fn u32(&mut self, v: u32) -> Result<(), Error> {
        self.bytes(&v.to_le_bytes())
    }
    pub(crate) fn text(&mut self, b: &[u8]) -> Result<(), Error> {
        let n = b.iter().position(|x| *x == 0).unwrap_or(b.len());
        self.bytes(&b[..n])?;
        self.byte(0)
    }
}
#[derive(Default)]
struct Service {
    session: Session,
    policy: access::Policy,
    transfer: cubes::Transfer,
}
impl Service {
    fn reset(&mut self) {
        self.session.close();
        self.policy.discard_guest();
        access::ONLINE.store(0, Release);
        self.transfer.reset();
        settings::cancel();
    }
    fn handle(
        &mut self,
        peer: u16,
        now: u64,
        mtu: u16,
        q: Request,
        out: &mut [u8],
    ) -> Result<(u8, usize), Error> {
        let id = q.id;
        let op = q.op;
        if op == INTRO {
            if self.session.current(now).is_some() {
                return Err(Error::Busy);
            }
            return self.policy.begin(peer, now, q.payload, out).map(|n| (0, n));
        }
        if op == HELLO {
            self.policy.check_peer(peer, q.payload)?;
            let n = self.session.hello(
                peer,
                now,
                id,
                q.payload,
                &self.policy.keys,
                access::random()?,
                out,
            )?;
            self.transfer.reset();
            settings::cancel();
            let slot = self.session.current(now).ok_or(Error::Access)?;
            access::ONLINE.store(slot as u8 + 1, Release);
            self.policy.authenticated(slot);
            return Ok((0, n));
        }
        let (slot, data) = self.session.verify(peer, now, id, op, q.payload)?;
        let grants = access::mask(slot).ok_or(Error::Access)?;
        let length = out.len() - TAG;
        let mut w = Output {
            data: &mut out[..length],
            used: 0,
        };
        let chunk = usize::from(mtu.saturating_sub(144)).min(2048);
        let result = (|| {
            let need = required(op)?;
            check(grants, need)?;
            if !access::allowed(slot, need) || !cube::modules_allowed() {
                return Err(Error::Access);
            }
            match (op, data) {
                (STATUS, []) => {
                    w.u16(grants)?;
                    w.u16(chunk as u16)?;
                    w.byte(slot as u8)?;
                    w.byte(RIGHTS.len() as u8)?;
                    w.byte(settings::COUNT as u8)?;
                    w.u32(if grants & READ != 0 {
                        settings::revision()
                    } else {
                        0
                    })?;
                    w.u32(if grants & LIST != 0 {
                        cube::plugin_revision()
                    } else {
                        0
                    })
                }
                (STATUS, [i]) => {
                    let r = RIGHTS.get(*i as usize).ok_or(Error::Bad)?;
                    w.u16(r.bit)?;
                    w.byte(r.sensitive as u8)?;
                    w.text(r.name.as_bytes())?;
                    w.text(r.description.as_bytes())
                }
                (INFO, []) => {
                    for s in [
                        env!("CARGO_PKG_VERSION").as_bytes(),
                        identity::DEVICE_NAME,
                        identity::FIRMWARE_VERSION,
                        crate::generated_symbols::TARGET_ID.as_bytes(),
                        cube::CUBE_TARGET,
                        cube::CUBE_AP,
                    ] {
                        w.text(s)?;
                    }
                    Ok(())
                }
                (CLOSE, []) => Ok(()),
                (SETTINGS | SET | RESULT, _) => settings::handle(op, data, grants, &mut w),
                _ => self.transfer.handle(op, data, slot, grants, chunk, &mut w),
            }
        })();
        let (code, n) = match result {
            Ok(()) => (0, w.used),
            Err(e) => (e as u8, 0),
        };
        let count = self.session.sign(id, op, code, out, n);
        if op == CLOSE && code == 0 {
            self.reset()
        }
        Ok((code, count))
    }
}
