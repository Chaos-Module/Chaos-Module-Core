//! Authenticated CCN1 extension. Only the local watch UI can grant rights to a new identity.
use crate::connect::Error;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use zeroize::Zeroize;

pub const VERSION: u8 = 1;
pub const HELLO: u8 = 0x80;
pub const STATUS: u8 = 0x81;
pub const CLOSE: u8 = 0x82;
pub const INFO: u8 = 0x83;
pub const CATALOG: u8 = 0x84;
pub const STATES: u8 = 0x85;
pub const BEGIN: u8 = 0x86;
pub const WRITE: u8 = 0x87;
pub const COMMIT: u8 = 0x88;
pub const ABORT: u8 = 0x89;
pub const REMOVE: u8 = 0x8a;
pub const SWITCH: u8 = 0x8b;
pub const SETTINGS: u8 = 0x8c;
pub const SET: u8 = 0x8d;
pub const RESULT: u8 = 0x8e;
pub const PROGRESS: u8 = 0x8f;
pub const INTRO: u8 = 0x90;
pub const TAG: usize = 32;
pub const SLOTS: usize = 3;
pub const IDLE: u64 = 30_000;

/// X25519 on the system link. The public keys and assigned index are bound to
/// the secret used by the existing HELLO proof. No grants are assigned here.
pub fn introduce(
    scalar: [u8; 32],
    request: &[u8],
    slot: u8,
) -> Result<([u8; 32], [u8; 16]), Error> {
    use curve25519_dalek::montgomery::MontgomeryPoint;
    use sha2::Digest;
    if request.len() != 33 || slot as usize >= SLOTS {
        return Err(Error::Bad);
    }
    if request[0] != VERSION {
        return Err(Error::Unsupported);
    }
    let peer = MontgomeryPoint(request[1..].try_into().unwrap());
    let mut shared = peer.mul_clamped(scalar).to_bytes();
    if shared == [0; 32] {
        return Err(Error::Access);
    }
    let public = MontgomeryPoint::mul_base_clamped(scalar).to_bytes();
    let mut digest = Sha256::new()
        .chain_update(b"CCN1-intro")
        .chain_update(request)
        .chain_update([slot])
        .chain_update(public)
        .chain_update(shared)
        .finalize();
    shared.zeroize();
    let key = digest[..16].try_into().unwrap();
    digest.as_mut_slice().zeroize();
    Ok((public, key))
}

pub struct Right {
    pub bit: u16,
    pub name: &'static str,
    pub description: &'static str,
    pub sensitive: bool,
}
macro_rules! registry {
    ($($key:ident=$bit:expr,$name:literal,$desc:literal,$risk:literal);+ $(;)?) => {
        $(pub const $key:u16=1<<$bit;)+
        pub const RIGHTS:&[Right]=&[$(Right{bit:$key,name:concat!($name,"\0"),description:concat!($desc,"\0"),sensitive:$risk},)+];
        pub const KNOWN:u16=0 $(|$key)+;
    }
}
registry! {
 DEVICE=0,"设备信息","读取机型、固件与版本",false;
 LIST=1,"模块目录","查看批准包与安装记录",false;
 LIVE=2,"运行状态","查看模块运行与变更",false;
 INSTALL=3,"安装模块","写入经批准的原生包",true;
 UPDATE=4,"更新模块","替换签名扩展，可能需重启",true;
 DELETE=5,"卸载模块","删除部署文件，保留设置",true;
 CONTROL=6,"启停模块","改变模块运行状态",true;
 READ=7,"读取设置","查看设备当前设置值",false;
 MODIFY=8,"修改设置","修改亮度和熄屏等设置",true;
 CLOCK=9,"调整时钟","改动日期和时间会影响记录",true;
}

pub fn required(op: u8) -> Result<u16, Error> {
    Ok(match op {
        STATUS | CLOSE | ABORT => 0,
        INFO => DEVICE,
        CATALOG => LIST,
        STATES => LIVE,
        BEGIN | WRITE | COMMIT | PROGRESS => DEVICE | LIST | LIVE,
        REMOVE => LIST | LIVE | DELETE,
        SWITCH => LIST | LIVE | CONTROL,
        SETTINGS | RESULT => READ,
        SET => READ,
        _ => return Err(Error::Unsupported),
    })
}
pub fn check(have: u16, need: u16) -> Result<(), Error> {
    if need & !KNOWN != 0 || have & need != need {
        Err(Error::Access)
    } else {
        Ok(())
    }
}
fn mac(key: &[u8], domain: &[u8], id: u32, op: u8, status: u8, data: &[u8]) -> Hmac<Sha256> {
    let mut h = Hmac::new_from_slice(key).unwrap();
    h.update(domain);
    h.update(&id.to_le_bytes());
    h.update(&[op, status]);
    h.update(data);
    h
}
#[derive(Default)]
pub struct Session {
    key: [u8; 32],
    last_hello: [u8; 16],
    peer: u16,
    slot: usize,
    last: u64,
    sequence: u32,
    open: bool,
}
impl Session {
    pub fn close(&mut self) {
        self.key.zeroize();
        self.open = false;
    }
    pub fn current(&self, now: u64) -> Option<usize> {
        (self.open && now.checked_sub(self.last)? < IDLE).then_some(self.slot)
    }
    pub fn hello(
        &mut self,
        peer: u16,
        now: u64,
        id: u32,
        body: &[u8],
        keys: &[[u8; 16]; SLOTS],
        nonce: [u8; 16],
        out: &mut [u8],
    ) -> Result<usize, Error> {
        if body.len() != 18 + TAG || out.len() < 17 + TAG {
            return Err(Error::Bad);
        }
        if body[0] != VERSION {
            return Err(Error::Unsupported);
        }
        let slot = body[1] as usize;
        let key = keys
            .get(slot)
            .filter(|k| **k != [0; 16])
            .ok_or(Error::Access)?;
        mac(key, b"pair", id, HELLO, 0, &body[..18])
            .verify_slice(&body[18..])
            .map_err(|_| Error::Access)?;
        if let Some(active) = self.current(now) {
            if active != slot || self.peer != peer {
                return Err(Error::Busy);
            }
            if self.last_hello == body[2..18] {
                return Err(Error::Sequence);
            }
        }
        if nonce == [0; 16] {
            return Err(Error::Io);
        }
        let mut k = mac(key, b"session", id, HELLO, 0, &body[..18]);
        k.update(&nonce);
        self.key = k.finalize().into_bytes().into();
        self.last_hello.copy_from_slice(&body[2..18]);
        self.peer = peer;
        self.slot = slot;
        self.open = true;
        self.sequence = 0;
        self.last = now;
        out[0] = VERSION;
        out[1..17].copy_from_slice(&nonce);
        Ok(self.sign(id, HELLO, 0, out, 17))
    }
    pub fn verify<'a>(
        &mut self,
        peer: u16,
        now: u64,
        id: u32,
        op: u8,
        body: &'a [u8],
    ) -> Result<(usize, &'a [u8]), Error> {
        let slot = self
            .current(now)
            .filter(|_| self.peer == peer)
            .ok_or(Error::Access)?;
        if body.len() < 4 + TAG {
            return Err(Error::Bad);
        }
        let (data, sig) = body.split_at(body.len() - TAG);
        mac(&self.key, b"request", id, op, 0, data)
            .verify_slice(sig)
            .map_err(|_| Error::Access)?;
        let seq = u32::from_le_bytes(data[..4].try_into().unwrap());
        if self.sequence.checked_add(1) != Some(seq) {
            return Err(Error::Sequence);
        }
        self.sequence = seq;
        self.last = now;
        Ok((slot, &data[4..]))
    }
    pub fn sign(&self, id: u32, op: u8, status: u8, out: &mut [u8], n: usize) -> usize {
        let mut tag = mac(
            &self.key,
            b"response",
            id,
            op,
            status,
            &self.sequence.to_le_bytes(),
        );
        tag.update(&out[..n]);
        out[n..n + TAG].copy_from_slice(&tag.finalize().into_bytes());
        n + TAG
    }
}
