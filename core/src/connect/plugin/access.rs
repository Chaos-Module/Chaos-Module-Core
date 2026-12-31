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
const GENERATE: u32 = 1 << 17;
static RECORDS: [AtomicU32; SLOTS] = [const { AtomicU32::new(0) }; SLOTS];
static LOADED: AtomicBool = AtomicBool::new(false);
static REQUEST: AtomicU32 = AtomicU32::new(0);
static CODE: [AtomicU8; 16] = [const { AtomicU8::new(0) }; 16];
static SHOW: AtomicU8 = AtomicU8::new(0);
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
        && super::super::p67::enabled()
        && ONLINE.load(Acquire) as usize == slot + 1
        && mask(slot).is_some_and(|v| check(v, need).is_ok())
}
pub fn change(slot: usize, value: Option<u16>) {
    if slot >= SLOTS || busy() {
        return;
    }
    let bits = match value {
        Some(v) if v & !KNOWN == 0 => PRESENT | v as u32,
        None => 0,
        _ => return,
    };
    let action = if bits != 0 && mask(slot).is_none() {
        GENERATE | PRESENT
    } else {
        bits
    };
    REQUEST.store(((slot as u32 + 1) << 24) | action, Release);
}
pub fn hide() {
    SHOW.store(0, Release);
    for b in &CODE {
        b.store(0, Relaxed)
    }
    REV.fetch_add(1, Release);
}
pub fn display(slot: usize) -> Option<[u8; 33]> {
    if SHOW.load(Acquire) as usize != slot + 1 {
        return None;
    }
    let mut text = [0; 33];
    let digits = b"0123456789abcdef";
    for (n, b) in CODE.iter().enumerate() {
        let v = b.load(Relaxed) as usize;
        text[n * 2] = digits[v >> 4];
        text[n * 2 + 1] = digits[v & 15];
    }
    (SHOW.load(Acquire) as usize == slot + 1).then_some(text)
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
    expires: u64,
    loaded: bool,
}
impl Policy {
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
            RECORDS[i].store(
                if self.keys[i] == [0; 16] {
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
        if SHOW.load(Acquire) != 0 && now >= self.expires {
            hide()
        }
        let req = REQUEST.load(Acquire);
        if req == 0 {
            return None;
        }
        let slot = ((req >> 24) - 1) as usize;
        let new = req & GENERATE != 0;
        let mut old = self.keys[slot];
        let previous = self.masks[slot];
        let result = (|| {
            if FAILED.load(Acquire) == 2 {
                return Err(-5);
            }
            if new {
                self.keys[slot] = random().map_err(|_| -5)?;
            } else if req & PRESENT == 0 {
                self.keys[slot].zeroize()
            }
            self.masks[slot] = req as u16;
            self.save()
        })();
        if result.is_ok() {
            hide();
            FAILED.store(0, Release);
            if new {
                for (b, v) in CODE.iter().zip(self.keys[slot]) {
                    b.store(v, Relaxed)
                }
                self.expires = now + 120_000;
                SHOW.store(slot as u8 + 1, Release);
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
