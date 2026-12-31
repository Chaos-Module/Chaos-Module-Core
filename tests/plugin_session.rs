#![allow(dead_code)]
#[path = "../core/src/connect/error.rs"]
mod connect;
use connect::Error;
#[path = "../core/src/connect/plugin/protocol.rs"]
mod protocol;
use hmac::{Hmac, Mac};
use protocol::*;
fn sign(key: &[u8], domain: &[u8], op: u8, body: &[u8]) -> Vec<u8> {
    let mut h = Hmac::<sha2::Sha256>::new_from_slice(key).unwrap();
    h.update(domain);
    h.update(&1u32.to_le_bytes());
    h.update(&[op, 0]);
    h.update(body);
    [body, &h.finalize().into_bytes()].concat()
}
#[test]
fn isolation_expiry_and_replay() {
    let mut session = Session::default();
    let mut keys = [[0; 16]; SLOTS];
    keys[0] = [7; 16];
    let mut out = [0; 64];
    let mut p = [0; 18];
    p[0] = VERSION;
    let hello = sign(&keys[0], b"pair", HELLO, &p);
    assert!(session
        .hello(5, 0, 1, &hello, &keys, [4; 16], &mut out)
        .is_ok());
    assert_eq!(
        session.hello(5, 1, 1, &hello, &keys, [6; 16], &mut out),
        Err(Error::Sequence)
    );
    assert_eq!(
        session.hello(6, 1, 1, &hello, &keys, [6; 16], &mut out),
        Err(Error::Busy)
    );
    let mut second = p;
    second[1] = 1;
    keys[1] = [8; 16];
    let other = sign(&keys[1], b"pair", HELLO, &second);
    assert_eq!(
        session.hello(5, 1, 1, &other, &keys, [6; 16], &mut out),
        Err(Error::Busy)
    );
    keys[1] = [0; 16];
    let k = sign(&keys[0], b"session", HELLO, &[&p[..], &[4; 16]].concat());
    let cmd = sign(&k[34..], b"request", REMOVE, &1u32.to_le_bytes());
    assert_eq!(session.verify(4, 1, 1, REMOVE, &cmd), Err(Error::Access));
    assert_eq!(session.verify(5, 1, 1, SET, &cmd), Err(Error::Access));
    assert!(session.verify(5, 1, 1, REMOVE, &cmd).is_ok());
    assert_eq!(session.verify(5, 2, 1, REMOVE, &cmd), Err(Error::Sequence));
    assert_eq!(session.current(IDLE + 1), None);
    p[1] = 1;
    assert!(session
        .hello(
            5,
            0,
            1,
            &sign(&keys[0], b"pair", HELLO, &p),
            &keys,
            [4; 16],
            &mut out
        )
        .is_err());
    p[0] = 2;
    assert_eq!(
        session.hello(
            5,
            0,
            1,
            &sign(&keys[0], b"pair", HELLO, &p),
            &keys,
            [4; 16],
            &mut out
        ),
        Err(Error::Unsupported)
    );
}
#[test]
fn rights_fail_closed() {
    let need = required(REMOVE).unwrap();
    assert!(check(KNOWN, need).is_ok());
    assert!(check(KNOWN ^ DELETE, need).is_err());
    assert!(required(0x50).is_err());
    assert!(check(0xffff, 0x8000).is_err());
}

#[test]
fn introduction_rejects_bad_versions_and_requires_a_contributory_peer() {
    let mut request = [0; 33];
    assert_eq!(introduce([3; 32], &request, 0), Err(Error::Unsupported));
    request[0] = VERSION;
    assert_eq!(introduce([3; 32], &request, 0), Err(Error::Access));
    request[1] = 9;
    let (public, key) = introduce([3; 32], &request, 0).unwrap();
    assert_ne!(key, [0; 16]);
    assert_ne!(public, [0; 32]);
    assert_ne!(key, introduce([3; 32], &request, 1).unwrap().1);
    assert_eq!(introduce([3; 32], &request, 3), Err(Error::Bad));
    assert!(required(INTRO).is_err());
}
