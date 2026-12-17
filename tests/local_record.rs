// SPDX-License-Identifier: Apache-2.0
#[path = "../core/src/local_record.rs"]
mod local_record;
use local_record::*;

#[test]
fn installation_is_bound_to_owner_manifest_and_exact_native_values() {
    let key = [1; 32];
    let manifest = [2; 32];
    let identity = b"test.package";
    let tag = installation(&key, &manifest, identity, None).unwrap();
    assert!(installation(&key, &manifest, identity, Some(&tag)).is_ok());
    for (k, m, id) in [
        ([9; 32], manifest, identity),
        (key, [4; 32], identity),
        (key, manifest, b"test.packagE"),
    ] {
        assert_eq!(installation(&k, &m, id, Some(&tag)), Err(-74));
    }
    assert_eq!(
        installation(&key, &manifest, identity, Some(&tag[..31])),
        Err(-74)
    );
    assert_eq!(
        installation(&key, &manifest, identity, Some(&seal(&key, identity))),
        Err(-74)
    );
}

#[test]
fn exact_envelope_rejects_truncation_tampering_and_other_owners() {
    let k = core::array::from_fn(|i| i as u8);
    let mut bytes = Vec::from(seal(&k, b"payload"));
    assert_eq!(
        bytes,
        [
            245, 103, 21, 136, 115, 30, 145, 180, 196, 168, 102, 163, 151, 15, 221, 188, 165, 212,
            58, 206, 10, 141, 71, 195, 15, 150, 3, 241, 151, 208, 52, 44
        ]
    );
    bytes.extend_from_slice(b"payload");
    assert_eq!(authenticated(&k, &bytes), Ok(&b"payload"[..]));
    assert_eq!(authenticated(&[0; 32], &bytes), Err(-74));
    for n in 0..bytes.len() {
        assert_eq!(authenticated(&k, &bytes[..n]), Err(-74));
        bytes[n] ^= 1;
        assert_eq!(authenticated(&k, &bytes), Err(-74));
        bytes[n] ^= 1;
    }
    assert!(authenticated(&k, &[0; SEALED + 1]).is_err());
}

#[test]
fn derived_key_and_scoped_verifiers_match_independent_vectors() {
    let key = core::array::from_fn(|i| i as u8);
    let mut digits = *b"043812";
    let mut root = [0; 32];
    derive(&key, &mut digits, &mut root).unwrap();
    assert_eq!(digits, [0; 6]);
    assert_eq!(
        root,
        [
            188, 228, 211, 83, 126, 203, 148, 72, 236, 170, 164, 245, 135, 62, 255, 226, 60, 46,
            205, 160, 247, 83, 97, 36, 49, 60, 109, 88, 25, 227, 238, 166
        ]
    );
    assert_eq!(
        verifier(&root, &[7; 16]),
        [
            43, 49, 54, 236, 218, 243, 241, 152, 48, 105, 120, 203, 66, 125, 78, 165, 233, 181,
            230, 132, 69, 83, 217, 165, 214, 2, 189, 44, 233, 40, 120, 218
        ]
    );
    assert_ne!(verifier(&root, &[7; 16]), verifier(&root, &[0; 16]));
    let mut invalid = *b"01234x";
    assert_eq!(derive(&key, &mut invalid, &mut root), Err(-22));
    assert_eq!(invalid, [0; 6]);
    assert_eq!(root, [0; 32]);
}
