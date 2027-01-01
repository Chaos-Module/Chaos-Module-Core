// SPDX-License-Identifier: Apache-2.0
#[path = "../core/src/cube_signature.rs"]
mod signature;
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use signature::*;

fn fixture() -> (Policy, Vec<u8>) {
    let key = SigningKey::from_bytes(&[11; 32]);
    let policy = Policy {
        key: key.verifying_key().to_bytes(),
        ap: [4; 32],
        id: b"sample",
        target: b"test-fw",
        name: b"Sample",
        baseline: 2,
    };
    let mut buf = vec![0; MODULE_OFFSET + 512];
    for (p, name, len) in [
        (0, b"manifest.cbm".as_slice(), 256u32),
        (MODULE_OFFSET - 39, b"module.ko", 80),
    ] {
        buf[p..p + 4].copy_from_slice(b"PK\x03\x04");
        buf[p + 18..p + 22].copy_from_slice(&len.to_le_bytes());
        buf[p + 22..p + 26].copy_from_slice(&len.to_le_bytes());
        buf[p + 26] = name.len() as u8;
        buf[p + 30..p + 30 + name.len()].copy_from_slice(name);
    }
    let cbm = &mut buf[42..298];
    cbm[..8].copy_from_slice(b"CBM1\x01\0\x01\0");
    cbm[8] = 3;
    cbm[12] = 1;
    cbm[16..48].copy_from_slice(&policy.ap);
    cbm[48..54].copy_from_slice(policy.id);
    cbm[80..86].copy_from_slice(policy.name);
    cbm[144..149].copy_from_slice(b"0.2.0");
    cbm[160..167].copy_from_slice(policy.target);
    cbm[192..224].fill(7);
    let n = buf.len();
    let end = &mut buf[n - 166..];
    end[..12].copy_from_slice(b"PK\x05\x06\0\0\0\0\x04\0\x04\0");
    end[12..16].copy_from_slice(&226u32.to_le_bytes());
    end[16..20].copy_from_slice(&((n - 166 - 226) as u32).to_le_bytes());
    end[20] = 144;
    end[22..38].copy_from_slice(b"Chaos/Cube/Ed/v1");
    end[38..42].copy_from_slice(&(n as u32).to_le_bytes());
    end[42] = 252;
    end[46..50].copy_from_slice(&(MODULE_OFFSET as u32).to_le_bytes());
    end[50] = 80;
    end[54..57].copy_from_slice(&[1, 7, 255]);
    resign(&mut buf);
    (policy, buf)
}

fn resign(buf: &mut [u8]) {
    let n = buf.len();
    let hash = Sha256::digest(&buf[..n - 144]);
    buf[n - 96..n - 64].copy_from_slice(&hash);
    let signature = SigningKey::from_bytes(&[11; 32]).sign(&buf[n - 144..n - 64]);
    buf[n - 64..].copy_from_slice(&signature.to_bytes());
}

fn read(policy: &Policy, mut src: &[u8], chunk: usize, host: usize) -> Result<Release, Error> {
    inspect(policy, host, |out| {
        let n = out.len().min(src.len()).min(chunk);
        out[..n].copy_from_slice(&src[..n]);
        src = &src[n..];
        Ok(n)
    })
}

#[test]
fn authenticated_headers_cover_short_reads_and_eof() {
    let (p, data) = fixture();
    for n in [1, 7, 39, 144, 166, 297, 511, 512] {
        let r = read(&p, &data, n, 252).unwrap();
        assert_eq!(r.identity.code, 3);
        assert_eq!(&r.identity.hash[..], Sha256::digest(&data).as_slice());
        assert_eq!(r.size, data.len());
        assert_eq!(r.module_hash, [7; 32]);
        assert_eq!(r.module_size, 80);
        assert_eq!(&r.pages[..4], &[1, 7, 255, 0]);
        assert_eq!(&r.version[..6], b"0.2.0\0");
    }
    assert!(matches!(read(&p, &data, 512, 248), Err(Error::HostTooOld)));
    assert!(matches!(
        inspect(&p, 252, |_| Err(Error::Io)),
        Err(Error::Io)
    ));
    assert!(matches!(inspect(&p, 252, |_| Ok(513)), Err(Error::Io)));
}

#[test]
fn signing_does_not_override_abi_target_or_route_checks() {
    let (p, data) = fixture();
    let n = data.len();
    for i in [
        0,
        42 + 6,
        42 + 8,
        42 + 16,
        42 + 48,
        42 + 80,
        42 + 145,
        42 + 160,
        MODULE_OFFSET - 1,
        n - 146,
        n - 144,
        n - 128,
        n - 120,
        n - 116,
        n - 112,
    ] {
        let mut bad = data.clone();
        bad[i] ^= 1;
        resign(&mut bad);
        assert!(
            matches!(read(&p, &bad, 512, 252), Err(Error::Invalid)),
            "offset {i}"
        );
    }
    let mut bad = data.clone();
    bad[n - 111] = 1;
    resign(&mut bad);
    assert!(read(&p, &bad, 512, 252).is_err());
    for i in [50, 1234, MODULE_OFFSET, n - 110, n - 75, n - 1] {
        let mut bad = data.clone();
        bad[i] ^= 1;
        assert!(read(&p, &bad, 512, 252).is_err());
    }
    assert!(read(&p, &data[..n - 1], 512, 252).is_err());
    let mut weak = p;
    weak.key = [0; 32];
    assert!(read(&weak, &data, 512, 252).is_err());
}

#[path = "../core/src/cube_update_state.rs"]
mod update_state;

#[test]
fn publish_trial_confirm_rollback_and_remove() {
    use update_state::{Bank, State, BYTES};
    let id = |code: u32| Identity {
        code,
        hash: [code as u8; 32],
    };
    let baseline = id(2);
    for legacy in [false, true] {
        let mut state = State::new(legacy, baseline);
        for code in 3..9 {
            let (pending, slot) = state.offer(id(code)).unwrap();
            assert!(matches!(slot, Bank::A | Bank::B) && slot != state.live);
            assert!(pending.offer(id(code - 1)).is_none());
            assert!(pending
                .offer(Identity {
                    code,
                    hash: [0x5a; 32]
                })
                .is_none());
            assert!(pending.offer(id(code)).unwrap().0 == pending);
            assert!(pending.offer(id(code + 1)).unwrap().1 == slot);
            assert!(pending.confirm().is_none());
            let trying = pending.begin().unwrap();
            assert!(trying.begin().is_none() && trying.offer(id(code + 1)).is_none());
            assert!(trying.rollback() == state);
            let ok = trying.confirm().unwrap();
            assert!(ok.offer(id(code)).unwrap().0 == ok);
            assert!(ok.removed().offer(id(code - 1)).is_none());
            assert!(ok.removed().offer(id(code)).unwrap().0.begin().is_some());
            for j in [state, pending, trying, ok, ok.removed()] {
                let bytes = j.encode();
                assert!(State::decode(&bytes, baseline) == Some(j));
                for i in 0..BYTES {
                    let mut damaged = bytes;
                    damaged[i] ^= 1;
                    assert!(State::decode(&damaged, baseline).is_none());
                }
            }
            let invalid = State {
                waiting: slot,
                next: id(code + 1),
                ..ok
            };
            assert!(State::decode(&invalid.encode(), baseline).is_none());
            state = ok;
        }
    }
}

#[test]
fn signed_only_first_install_has_no_legacy_fallback() {
    use update_state::{Bank, State};
    let base = Identity {
        code: 0,
        hash: [19; 32],
    };
    let new = State::new(true, base);
    assert_eq!(new.live, Bank::Empty);
    assert!(new.offer(base).is_none());
    let forged = State {
        live: Bank::Legacy,
        ..new
    };
    assert!(State::decode(&forged.encode(), base).is_none());
    let first = Identity {
        code: 1,
        hash: [24; 32],
    };
    let pending = new.offer(first).unwrap().0.begin().unwrap();
    assert!(State::decode(&pending.encode(), base).unwrap().rollback() == new);
    let installed = pending.confirm().unwrap();
    assert_eq!(installed.live, Bank::A);
    assert!(installed.removed().offer(base).is_none());
}

#[test]
fn staged_image_has_its_own_authenticated_extent() {
    let (mut policy, mut data) = fixture();
    policy.target = b"band9pro-3.1.190";
    data[202..202 + policy.target.len()].copy_from_slice(policy.target);
    data.splice(MODULE_OFFSET + 80..MODULE_OFFSET + 80, [0; 131]);
    let header = MODULE_OFFSET + 80;
    let offset = header + 41;
    let len = 90;
    data[header..header + 4].copy_from_slice(b"PK\x03\x04");
    data[header + 18] = len;
    data[header + 22] = len;
    data[header + 26] = 11;
    data[header + 30..offset].copy_from_slice(b"module.n67b");
    data[offset..offset + len as usize].fill(0x3c);
    let end = data.len() - 166;
    let size = data.len() as u32;
    data[end + 16..end + 20].copy_from_slice(&((end - 226) as u32).to_le_bytes());
    data[end + 38..end + 42].copy_from_slice(&size.to_le_bytes());
    data[end + 8] = 5;
    data[end + 10] = 5;
    data[end + 46..end + 50].copy_from_slice(&(offset as u32).to_le_bytes());
    data[end + 50] = len;
    resign(&mut data);
    for chunk in [1, 13, 41, 512] {
        let release = read(&policy, &data, chunk, 252).unwrap();
        assert_eq!(release.module_offset, offset);
        assert_eq!(release.module_size, 90);
        assert_eq!(release.module_hash[..], Sha256::digest([0x3c; 90])[..]);
    }
    for i in [header + 18, header + 30, end + 46, end + 50, end + 8] {
        let mut bad = data.clone();
        bad[i] ^= 1;
        resign(&mut bad);
        assert!(matches!(read(&policy, &bad, 23, 252), Err(Error::Invalid)));
    }
    data[offset] ^= 1;
    assert!(matches!(read(&policy, &data, 512, 252), Err(Error::Invalid)));
}
