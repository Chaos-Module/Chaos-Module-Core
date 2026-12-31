//! Only the watch UI posts policy changes. The Connect worker owns durable keys.
use super::protocol::*;
use crate::{
    connect::Error,
    platform::{self, native_modules as fs, p67_storage as disk},
};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering::*};
use sha2::{Digest, Sha256};
use zeroize::Zeroize;
const ROOT: &[u8] = b"/data/chaos/connect\0";
const STORE: &[u8] = b"/data/chaos/connect/plugins.bin\0";
const TEMP: &[u8] = b"/data/chaos/connect/plugins.new\0";
const LEN: usize = 4 + 18 * SLOTS;
const PRESENT: u32 = 1 << 16;
static IDENTITY: [AtomicU32; SLOTS] = [const { AtomicU32::new(0) }; SLOTS];
static EXPECTED: AtomicU32 = AtomicU32::new(0);
static RECORDS: [AtomicU32; SLOTS] = [const { AtomicU32::new(0) }; SLOTS];
static LOADED: AtomicBool = AtomicBool::new(false);
static REQUEST: AtomicU32 = AtomicU32::new(0);
pub static ONLINE: AtomicU8 = AtomicU8::new(0);
pub static FAILED: AtomicU8 = AtomicU8::new(0);
pub static REV: AtomicU32 = AtomicU32::new(0);
pub fn busy() -> bool {
    !LOADED.load(Acquire) || REQUEST.load(Acquire) != 0
}
pub fn mask(slot: usize) -> Option<u16> {
    let r = RECORDS.get(slot)?.load(Acquire);
    (r & PRESENT != 0).then_some(r as u16)
}
pub fn allowed(slot: usize, need: u16) -> bool {
    !busy()
        && super::super::transport::enabled()
        && ONLINE.load(Acquire) as usize == slot + 1
        && mask(slot).is_some_and(|v| check(v, need).is_ok())
}
pub fn change(slot: usize, revision: u32, value: Option<u16>) {
    if slot >= SLOTS || busy() {
        return;
    }
    let bits = match value {
        Some(v) if v & !KNOWN == 0 => PRESENT | v as u32,
        None => 0,
        _ => return,
    };
    EXPECTED.store(revision, Relaxed);
    REQUEST.store(((slot as u32 + 1) << 24) | bits, Release);
}
pub fn fingerprint(slot: usize) -> [u8; 9] {
    let number = IDENTITY[slot].load(Acquire);
    let mut text = [0; 9];
    for (n, b) in text[..8].iter_mut().enumerate() {
        *b = b"0123456789abcdef"[((number >> (28 - 4 * n)) & 15) as usize];
    }
    text
}
pub fn random() -> Result<[u8; 16], Error> {
    let mut key = [0; 16];
    disk::File::open(b"/dev/urandom\0", platform::O_RDONLY)
        .and_then(|f| f.read(&mut key))
        .map_err(|_| Error::Io)?;
    if key.iter().all(|x| *x == key[0]) {
        return Err(Error::Io);
    }
    Ok(key)
}
#[derive(Default)]
pub struct Policy {
    pub keys: [[u8; 16]; SLOTS],
    masks: [u16; SLOTS],
    // A new key stays in memory until the user actually grants a right.
    guest: Option<usize>,
    pending: Option<(usize, u16, u64)>,
    loaded: bool,
}
impl Policy {
    pub fn discard_guest(&mut self) {
        if let Some(slot) = self.guest.take() {
            self.keys[slot].zeroize();
            if self.pending.take().is_none() {
                self.publish();
            }
        }
    }
    pub fn begin(
        &mut self,
        peer: u16,
        now: u64,
        request: &[u8],
        out: &mut [u8],
    ) -> Result<usize, Error> {
        if busy() {
            return Err(Error::Busy);
        }
        if FAILED.load(Acquire) == 2 {
            return Err(Error::Io);
        }
        self.discard_guest();
        let slot = self
            .keys
            .iter()
            .position(|key| *key == [0; 16])
            .ok_or(Error::Exists)?;
        let mut secret = zeroize::Zeroizing::new([0; 32]);
        secret[..16].copy_from_slice(&random()?);
        secret[16..].copy_from_slice(&random()?);
        let (public, key) = introduce(*secret, request, slot as u8)?;
        self.keys[slot] = key;
        self.masks[slot] = 0;
        self.guest = Some(slot);
        self.pending = Some((slot, peer, now + IDLE));
        out[0] = slot as u8;
        out[1..33].copy_from_slice(&public);
        Ok(33)
    }
    pub fn check_peer(&self, peer: u16, payload: &[u8]) -> Result<(), Error> {
        if let Some((slot, owner, _)) = self.pending {
            if payload.get(1) == Some(&(slot as u8)) && peer != owner {
                return Err(Error::Access);
            }
        }
        Ok(())
    }
    pub fn authenticated(&mut self, slot: usize) {
        if self.guest == Some(slot) {
            if self.pending.take().is_some() {
                self.publish();
            }
        } else {
            self.discard_guest();
        }
    }
    fn load(&mut self) -> Result<(), i32> {
        if !platform::directory::ensure_directory(ROOT) {
            return Err(-5);
        }
        let mut data = zeroize::Zeroizing::new([0u8; LEN + 32]);
        match disk::File::open(STORE, platform::O_RDONLY) {
            Err(-2) => return Ok(()),
            r => {
                let f = r?;
                f.read(&mut *data)?;
                f.eof()?;
            }
        }
        if &data[..4] != b"CAP1" || data[LEN..] != Sha256::digest(&data[..LEN])[..] {
            return Err(-74);
        }
        for (i, row) in data[4..LEN].chunks_exact(18).enumerate() {
            self.keys[i].copy_from_slice(&row[..16]);
            self.masks[i] = u16::from_le_bytes([row[16], row[17]]) & KNOWN;
        }
        Ok(())
    }
    fn save(&self) -> Result<(), i32> {
        let mut data = zeroize::Zeroizing::new([0u8; LEN + 32]);
        data[..4].copy_from_slice(b"CAP1");
        for (i, row) in data[4..LEN].chunks_exact_mut(18).enumerate() {
            if self.guest == Some(i) && self.masks[i] == 0 {
                continue;
            }
            row[..16].copy_from_slice(&self.keys[i]);
            row[16..].copy_from_slice(&self.masks[i].to_le_bytes());
        }
        let digest = Sha256::digest(&data[..LEN]);
        data[LEN..].copy_from_slice(&digest);
        disk::stage(TEMP, &*data)?;
        if !fs::rename_path(TEMP, STORE) {
            return Err(-5);
        }
        Ok(())
    }
    fn publish(&self) {
        for i in 0..SLOTS {
            let digest = Sha256::digest(self.keys[i]);
            IDENTITY[i].store(u32::from_be_bytes(digest[..4].try_into().unwrap()), Release);
            RECORDS[i].store(
                if self.keys[i] == [0; 16] || self.pending.is_some_and(|(n, _, _)| n == i) {
                    0
                } else {
                    PRESENT | self.masks[i] as u32
                },
                Release,
            );
        }
        REV.fetch_add(1, Release);
    }
    pub fn tick(&mut self, now: u64) -> Option<u16> {
        if !self.loaded {
            self.loaded = true;
            if self.load().is_err() {
                FAILED.store(2, Release);
            }
            self.publish();
            LOADED.store(true, Release);
        }
        if self.pending.is_some_and(|(_, _, until)| now >= until) {
            self.discard_guest()
        }
        let req = REQUEST.load(Acquire);
        if req == 0 {
            return None;
        }
        let slot = ((req >> 24) - 1) as usize;
        if EXPECTED.load(Relaxed) != REV.load(Acquire) || mask(slot).is_none() {
            REQUEST.store(0, Release);
            return None;
        }
        let mut old = self.keys[slot];
        let previous = self.masks[slot];
        let result = (|| {
            if FAILED.load(Acquire) == 2 {
                return Err(-5);
            }
            if req & PRESENT == 0 {
                self.keys[slot].zeroize()
            }
            self.masks[slot] = req as u16;
            self.save()
        })();
        if result.is_ok() {
            FAILED.store(0, Release);
            if self.guest == Some(slot) {
                self.guest = None;
            }
        } else {
            self.keys[slot] = old;
            self.masks[slot] = previous;
            if FAILED.load(Acquire) != 2 {
                FAILED.store(1, Release)
            }
        }
        old.zeroize();
        self.publish();
        REQUEST.store(0, Release);
        if result.is_ok() && ONLINE.load(Acquire) as usize == slot + 1 {
            Some(if req & PRESENT == 0 {
                u16::MAX
            } else {
                previous & !self.masks[slot]
            })
        } else {
            None
        }
    }
}
