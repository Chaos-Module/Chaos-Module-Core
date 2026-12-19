// SPDX-License-Identifier: Apache-2.0
//! Module-owned records. No route, application or access policy lives here.
use hmac::{Hmac, Mac};
use sha2::Sha256;
use zeroize::Zeroize;

type Mac256 = Hmac<Sha256>;
pub(crate) const TAG: usize = 32;
pub(crate) const LIMIT: usize = 12 * 1024;
pub(crate) const SEALED: usize = LIMIT + TAG;

fn keyed(key: &[u8; 32], domain: &[u8]) -> Mac256 {
    // HMAC accepts any key size, including this fixed 32-byte key.
    let mut mac = Mac256::new_from_slice(key).unwrap();
    mac.update(domain);
    mac
}

pub(crate) fn seal(key: &[u8; 32], bytes: &[u8]) -> [u8; TAG] {
    let mut mac = keyed(key, b"Chaos/local-record/v1");
    mac.update(bytes);
    mac.finalize().into_bytes().into()
}

/// Separate domain from Cube writes. An authenticated settings payload
/// must never be usable as a native application installation receipt.
pub(crate) fn installation(
    key: &[u8; 32],
    manifest: &[u8; 32],
    identity: &[u8],
    expected: Option<&[u8]>,
) -> Result<[u8; TAG], i32> {
    #[cfg(chaos_p65)]
    let domain = b"Chaos/p65-3.100.031/installed/v1";
    #[cfg(not(chaos_p65))]
    let domain = b"Chaos/p67-3.101.043/installed/v1";
    let mut mac = keyed(key, domain);
    mac.update(manifest);
    mac.update(identity);
    if let Some(tag) = expected {
        mac.verify_slice(tag).map_err(|_| -74)?;
        return Ok([0; TAG]);
    }
    Ok(mac.finalize().into_bytes().into())
}

pub(crate) fn authenticated<'a>(key: &[u8; 32], sealed: &'a [u8]) -> Result<&'a [u8], i32> {
    if !(TAG + 1..=SEALED).contains(&sealed.len()) {
        return Err(-74);
    }
    let (tag, bytes) = sealed.split_at(TAG);
    let mut mac = keyed(key, b"Chaos/local-record/v1");
    mac.update(bytes);
    mac.verify_slice(tag).map_err(|_| -74)?;
    Ok(bytes)
}

// One slow derivation per attempt, even when selecting among several records.
// The local installation key is kept in a separate file. It is not a hardware
// secret. A copy of the whole filesystem can be attacked offline.
pub(crate) fn derive(key: &[u8; 32], digits: &mut [u8], output: &mut [u8]) -> Result<(), i32> {
    output.zeroize();
    if digits.len() != 6 || !digits.iter().all(u8::is_ascii_digit) || output.len() != TAG {
        digits.zeroize();
        return Err(-22);
    }
    let mut salt = keyed(key, b"Chaos/local-derive/v1").finalize().into_bytes();
    pbkdf2::pbkdf2_hmac::<Sha256>(digits, &salt, 4096, output);
    digits.zeroize();
    salt.as_mut_slice().zeroize();
    Ok(())
}

pub(crate) fn verifier(master: &[u8; TAG], nonce: &[u8; 16]) -> [u8; TAG] {
    let mut mac = keyed(master, b"Chaos/local-verifier/v1");
    mac.update(nonce);
    mac.finalize().into_bytes().into()
}
