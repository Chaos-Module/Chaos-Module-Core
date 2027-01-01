// SPDX-License-Identifier: Apache-2.0
//! v1 detached profile. Only the authenticated CBM1, native span and public
//! page list are executable metadata. Never extract ZIP names onto the device.
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};

pub const MAX_BYTES: usize = 4 * 1024 * 1024;
const COMMENT: usize = 144;
const EOCD: usize = 22;
const TAIL: usize = EOCD + COMMENT;
const MANIFEST: usize = 30 + 12;
const NATIVE: usize = 30 + 9;
pub const MODULE_OFFSET: usize = MANIFEST + 256 + 30 + 8 + (12 + 90 * 90 * 4) + NATIVE;

pub struct Policy {
    pub key: [u8; 32],
    pub ap: [u8; 32],
    pub target: &'static [u8],
    pub id: &'static [u8],
    pub name: &'static [u8],
    pub baseline: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Identity {
    pub code: u32,
    pub hash: [u8; 32],
}

#[derive(Clone, Copy)]
pub struct Release {
    pub identity: Identity,
    pub size: usize,
    pub module_offset: usize,
    pub module_size: usize,
    pub module_hash: [u8; 32],
    pub version: [u8; 16],
    pub pages: [u8; 16],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Io,
    Invalid,
    HostTooOld,
}

fn word(data: &[u8], pos: usize) -> u32 {
    u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap())
}

fn padded(field: &[u8], expected: &[u8]) -> bool {
    expected.len() < field.len()
        && field.starts_with(expected)
        && field[expected.len()..].iter().all(|&x| x == 0)
}

fn version(field: &[u8]) -> bool {
    let Some(end) = field.iter().position(|&x| x == 0) else {
        return false;
    };
    let mut parts = field[..end].split(|&x| x == b'.');
    field[end..].iter().all(|&x| x == 0)
        && (0..3).all(|_| {
            parts
                .next()
                .is_some_and(|part| !part.is_empty() && part.iter().all(u8::is_ascii_digit))
        })
        && parts.next().is_none()
}

fn local(header: &[u8], name: &[u8], len: usize) -> bool {
    header.starts_with(b"PK\x03\x04")
        && header[6..10] == [0; 4]
        && word(header, 18) as usize == len
        && word(header, 22) as usize == len
        && word(header, 26) as usize == name.len()
        && &header[30..] == name
}

fn capture(dst: &mut [u8], start: usize, src: &[u8], pos: usize) {
    let first = start.max(pos);
    let end = (start + dst.len()).min(pos + src.len());
    if first < end {
        dst[first - start..end - start].copy_from_slice(&src[first - pos..end - pos]);
    }
}

/// Hash exactly the bytes copied by the caller. Retain only the fixed headers
/// and the trailing EOCD/comment, including across arbitrary short reads.
#[inline(never)]
pub fn inspect(
    policy: &Policy,
    host_size: usize,
    mut read: impl FnMut(&mut [u8]) -> Result<usize, Error>,
) -> Result<Release, Error> {
    use Error::*;
    let mut manifest = [0u8; MANIFEST + 256];
    let mut native = [0u8; NATIVE];
    let staged = policy.target == b"band9pro-3.1.190";
    const PLAN: usize = 30 + b"module.n67b".len();
    let mut plan = [0u8; PLAN];
    let mut plan_hash = Sha256::new();
    let mut module_offset = MODULE_OFFSET;
    let mut buf = [0u8; TAIL + 512];
    let mut hash = Sha256::new();
    let mut size = 0;
    let mut held = 0;
    loop {
        let n = read(&mut buf[held..held + 512])?;
        if n == 0 {
            break;
        }
        if n > 512 {
            return Err(Io);
        }
        if size + n > MAX_BYTES {
            return Err(Invalid);
        }
        let input = &buf[held..held + n];
        capture(&mut manifest, 0, input, size);
        capture(&mut native, MODULE_OFFSET - NATIVE, input, size);
        if staged && size + n >= MODULE_OFFSET {
            // Validate bounds before using lengths from either local header.
            let elf_size = word(&native, 18) as usize;
            if !(52..=MAX_BYTES).contains(&elf_size) {
                return Err(Invalid);
            }
            let header = MODULE_OFFSET + elf_size;
            capture(&mut plan, header, input, size);
            module_offset = header + PLAN;
            if size + n >= module_offset {
                let length = word(&plan, 18) as usize;
                if !(80..=MAX_BYTES).contains(&length) {
                    return Err(Invalid);
                }
                let start = size.max(module_offset);
                let stop = (size + n).min(module_offset + length);
                if stop > start {
                    plan_hash.update(&input[start - size..stop - size]);
                }
            }
        }
        size += n;
        held += n;
        if held > TAIL {
            hash.update(&buf[..held - TAIL]);
            buf.copy_within(held - TAIL..held, 0);
            held = TAIL;
        }
    }
    if size < MODULE_OFFSET + 52 + TAIL || !local(&manifest[..MANIFEST], b"manifest.cbm", 256) {
        return Err(Invalid);
    }
    let cbm = &manifest[MANIFEST..];
    let end = &buf[..EOCD];
    let msg = &buf[EOCD..EOCD + 80];
    let sig = Signature::from_bytes(buf[EOCD + 80..TAIL].try_into().unwrap());
    let directory = word(end, 16) as usize;
    let module_size = word(msg, 28) as usize;
    let code = word(cbm, 8);
    let pages: [u8; 16] = msg[32..48].try_into().unwrap();
    let count = pages.iter().position(|&x| x == 0).unwrap_or(16);
    let entries = if staged { 5u16 } else { 4u16 };
    let elf_size = if staged {
        word(&native, 18) as usize
    } else {
        module_size
    };
    if !end.starts_with(b"PK\x05\x06\0\0\0\0")
        || end[8..10] != entries.to_le_bytes()
        || end[10..12] != entries.to_le_bytes()
        || (staged && !local(&plan, b"module.n67b", module_size))
        || end[20..] != (COMMENT as u16).to_le_bytes()
        || directory.checked_add(word(end, 12) as usize) != Some(size - TAIL)
        || !msg.starts_with(b"Chaos/Cube/Ed/v1")
        || word(msg, 16) as usize != size
        || word(msg, 24) as usize != module_offset
        || module_size < 52
        || module_offset
            .checked_add(module_size)
            .is_none_or(|limit| limit >= directory)
        || !local(&native, b"module.ko", elf_size)
        || !cbm.starts_with(b"CBM1\x01\0\x01\0")
        || word(cbm, 12) != 1
        || code <= policy.baseline
        || cbm[16..48] != policy.ap
        || !padded(&cbm[48..80], policy.id)
        || !padded(&cbm[80..144], policy.name)
        || !version(&cbm[144..160])
        || !padded(&cbm[160..192], policy.target)
        || count == 0
        || pages[count..].iter().any(|&x| x != 0)
        || (0..count).any(|i| pages[..i].contains(&pages[i]))
    {
        return Err(Invalid);
    }
    hash.update(end);
    if hash.clone().finalize()[..] != msg[48..80] {
        return Err(Invalid);
    }
    let key = VerifyingKey::from_bytes(&policy.key).map_err(|_| Invalid)?;
    key.verify_strict(msg, &sig).map_err(|_| Invalid)?;
    let minimum = word(msg, 20) as usize;
    if minimum < 20 || minimum % 4 != 0 {
        return Err(Invalid);
    }
    if minimum > host_size {
        return Err(HostTooOld);
    }
    hash.update(&buf[EOCD..TAIL]);
    Ok(Release {
        identity: Identity {
            code,
            hash: hash.finalize().into(),
        },
        size,
        module_offset,
        module_size,
        module_hash: if staged {
            plan_hash.finalize().into()
        } else {
            cbm[192..224].try_into().unwrap()
        },
        version: cbm[144..160].try_into().unwrap(),
        pages,
    })
}
