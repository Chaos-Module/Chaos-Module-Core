#[path = "../core/src/connect/wire.rs"]
mod wire;

const HELLO: &[u8] = b"\x08\0\x10\xb4\xa4\xd0\x91\x01\xb2\x01\x26\x4a\x24\x0a\x10\x0a\x0cChaosConnect\x12\0\x12\x10CCN1\x01\0\x01\0\x34\x12\0\0\xd0\xf4\xa6\xad";

#[test]
fn decodes_the_android_reference_frame_and_preserves_reply_identity() {
    let request = wire::Request::decode(HELLO).expect("Android golden vector");
    assert_eq!(request.id, 0x1234_1234);
    assert_eq!(request.op, 1);
    assert!(request.payload.is_empty());
    let mut out = [0; wire::MAX_RECORD];
    let size = request.encode_reply(0, &[1; 2048], &mut out).unwrap();
    assert_eq!(
        u32::from_le_bytes(out[..4].try_into().unwrap()) as usize,
        size - 4
    );
    assert!(out[4..size]
        .windows(12)
        .any(|head| head == b"CCN1\x01\x01\x01\0\x34\x12\0\x08"));
    assert_eq!(&out[size - 2048..size], &[1; 2048]);
}

#[test]
fn rejects_damaged_or_ambiguous_records() {
    for size in 0..HELLO.len() {
        assert!(wire::Request::decode(&HELLO[..size]).is_none());
    }
    let mut broken = HELLO.to_vec();
    *broken.last_mut().unwrap() ^= 1;
    assert!(wire::Request::decode(&broken).is_none());
    broken.copy_from_slice(HELLO);
    broken[3] ^= 1;
    assert!(wire::Request::decode(&broken).is_none());
    broken.copy_from_slice(HELLO);
    broken.extend_from_slice(&[8, 0]);
    assert!(wire::Request::decode(&broken).is_none());
}

#[test]
fn accepts_full_width_optional_varints_and_rejects_overflow() {
    let mut frame = HELLO.to_vec();
    frame.extend_from_slice(&[0x78, 255, 255, 255, 255, 255, 255, 255, 255, 255, 1]);
    assert_eq!(wire::Request::decode(&frame).unwrap().id, 0x1234_1234);
    *frame.last_mut().unwrap() = 2;
    assert!(wire::Request::decode(&frame).is_none());
}

#[test]
fn assembles_fragmented_records_and_clears_invalid_lengths() {
    let mut stream = wire::Stream::new();
    let mut framed = (HELLO.len() as u32).to_le_bytes().to_vec();
    framed.extend_from_slice(HELLO);
    let mut decoded = 0;
    for part in framed.chunks(3) {
        assert!(stream.feed(part, |record| {
            assert_eq!(record, HELLO);
            decoded += 1;
        }));
    }
    assert_eq!(decoded, 1);
    assert!(!stream.feed(&u32::MAX.to_le_bytes(), |_| panic!("invalid length")));
    assert!(
        stream.feed(&[framed.as_slice(), &framed].concat(), |record| {
            assert_eq!(record, HELLO);
            decoded += 1;
        })
    );
    assert_eq!(decoded, 3);
}
