#[path = "../core/src/connect/mod.rs"]
mod connect;

#[cfg(test)]
use connect::Session;
use connect::{Error, Mailbox, Mailboxes, Module};
use std::{cell::RefCell, rc::Rc};

#[cfg(not(test))]
fn main() {
    use connect::serial::{Carrier, Serial};
    use std::io::{Read, Write};

    struct Pipe<R, W> {
        input: R,
        output: W,
    }

    impl<R: Read, W: Write> Serial for Pipe<R, W> {
        fn read(&mut self, output: &mut [u8]) -> Result<usize, ()> {
            let limit = output.len().min(128);
            match self.input.read(&mut output[..limit]) {
                Ok(0) | Err(_) => Err(()),
                Ok(size) => Ok(size),
            }
        }

        fn write(&mut self, bytes: &[u8]) -> Result<usize, ()> {
            let size = self
                .output
                .write(&bytes[..bytes.len().min(64)])
                .map_err(|_| ())?;
            self.output.flush().map_err(|_| ())?;
            Ok(size)
        }
    }

    let store = Store::default();
    let mut carrier = Carrier::new(store.clone(), &module);
    let clock = std::time::Instant::now();
    let now = || clock.elapsed().as_millis() as u64;
    let media = std::env::args().any(|arg| arg == "--media");
    let read_only = media || std::env::args().any(|arg| arg == "--read-only");
    let mut pipe = Pipe {
        input: std::io::stdin().lock(),
        output: std::io::stdout().lock(),
    };
    carrier.attach(77, now());
    while carrier.poll(&mut pipe, now()) {
        // Emulate a local watch confirmation. The Flutter peer cannot call it.
        if let Some(epoch) = carrier.pending_approval(now()) {
            if media {
                assert!(carrier.decide_media(epoch, now()));
            } else {
                assert!(carrier.decide(epoch, Some(!read_only), now()));
            }
        }
    }
    assert_eq!(
        store.0.borrow().published,
        (!read_only).then(|| (Mailbox::Incoming(0), b"123456789".to_vec()))
    );
}

#[cfg(test)]
const CATALOG: &[u8] = b"/data/chaos/cube.catalog";
const CATALOG_CONTENT: &[u8] = b"chaos-cube 1 p67-3.101.043 aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\nsample bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\n";
const SNAPSHOT: &[u8] = b"chaos-cube-status 1\nsample active\n";
#[cfg(test)]
const STATUS: &[u8] = b"/data/chaos/cube.status";
#[cfg(test)]
const TEMP: &[u8] = b"/data/chaos/cube-sample.incoming.0123456789abcdef";
#[cfg(test)]
const INCOMING: &[u8] = b"/data/chaos/cube-sample.incoming";

#[derive(Default)]
struct Files {
    calls: Vec<&'static str>,
    published: Option<(Mailbox, Vec<u8>)>,
}

#[derive(Clone, Default)]
struct Store(Rc<RefCell<Files>>);

impl Mailboxes for Store {
    type Reader = Vec<u8>;
    type Stage = Vec<u8>;

    const MEDIA: bool = true;
    const FILES: bool = true;
    fn mkdir_file(&mut self, _: &[u8]) -> Result<(), Error> {
        self.0.borrow_mut().calls.push("mkdir");
        Ok(())
    }
    fn remove_file(&mut self, _: &[u8], _: bool) -> Result<(), Error> {
        self.0.borrow_mut().calls.push("remove");
        Ok(())
    }
    fn rename_file(&mut self, _: &[u8], _: &[u8]) -> Result<(), Error> {
        self.0.borrow_mut().calls.push("rename");
        Ok(())
    }
    fn stage_file(&mut self, _: &[u8], _: u32, _: bool) -> Result<Vec<u8>, Error> {
        self.0.borrow_mut().calls.push("ordinary file");
        Ok(Vec::new())
    }
    const SELECTABLE: u8 = connect::grants::ENABLED;
    fn list_media(
        &mut self,
        path: &[u8],
        offset: u32,
        limit: u8,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        if path != b"/data/chaos/media" || offset != 0 || limit == 0 {
            return Err(Error::Access);
        }
        let name = b"chaos-1680000000000.png";
        let header = [1, 0, 0, 0, 1, 0, name.len() as u8];
        let listing = [
            header.as_slice(),
            name,
            &[0],
            &10243u32.to_le_bytes(),
            &[0; 4],
        ]
        .concat();
        out[..listing.len()].copy_from_slice(&listing);
        Ok(listing.len())
    }
    fn stat_media(&mut self, path: &[u8]) -> Result<(bool, u32), Error> {
        match path {
            b"/data/chaos/media" => Ok((true, 0)),
            b"/data/chaos/media/chaos-1680000000000.png" => Ok((false, 10243)),
            _ => Err(Error::Access),
        }
    }
    fn open_media(&mut self, path: &[u8]) -> Result<(Vec<u8>, u32), Error> {
        let (dir, size) = self.stat_media(path)?;
        if dir {
            return Err(Error::Access);
        }
        Ok(((0..size).map(|i| i as u8).collect(), size))
    }
    fn size(&mut self, path: Mailbox) -> Result<u32, Error> {
        self.0.borrow_mut().calls.push("stat");
        self.open(path).map(|(_, size)| size)
    }
    fn open(&mut self, path: Mailbox) -> Result<(Vec<u8>, u32), Error> {
        let bytes = match path {
            Mailbox::Catalog => CATALOG_CONTENT,
            Mailbox::StatusSnapshot => SNAPSHOT,
            _ => return Err(Error::NotFound),
        };
        Ok((bytes.to_vec(), bytes.len() as u32))
    }
    fn read(&mut self, reader: &mut Vec<u8>, offset: u32, out: &mut [u8]) -> Result<usize, Error> {
        let bytes = reader.get(offset as usize..).ok_or(Error::Bad)?;
        let size = bytes.len().min(out.len());
        out[..size].copy_from_slice(&bytes[..size]);
        Ok(size)
    }
    fn close(&mut self, _: Vec<u8>) {
        self.0.borrow_mut().calls.push("close");
    }
    fn stage(&mut self) -> Result<Vec<u8>, Error> {
        self.0.borrow_mut().calls.push("stage");
        Ok(Vec::new())
    }
    fn append(&mut self, stage: &mut Vec<u8>, bytes: &[u8]) -> Result<(), Error> {
        stage.extend(bytes);
        Ok(())
    }
    fn publish(&mut self, stage: &mut Vec<u8>, path: Mailbox) -> Result<(), Error> {
        let mut files = self.0.borrow_mut();
        if files
            .published
            .as_ref()
            .is_some_and(|(current, _)| *current == path)
        {
            return Err(Error::Exists);
        }
        files.published = Some((path, std::mem::take(stage)));
        Ok(())
    }
    fn discard(&mut self, _: Vec<u8>) {
        self.0.borrow_mut().calls.push("discard");
    }
}

fn module(index: usize) -> Option<Module> {
    (index == 0).then_some(Module {
        id: b"sample",
        length: 9,
    })
}

#[cfg(test)]
fn crc(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 0 {
                crc >> 1
            } else {
                (crc >> 1) ^ 0xedb8_8320
            };
        }
    }
    !crc
}

#[cfg(test)]
fn record(op: u8, payload: &[u8]) -> Vec<u8> {
    let mut frame = b"CCN1\x01\0\0\0\x01\0\0\0".to_vec();
    frame[6] = op;
    frame[10..12].copy_from_slice(&(payload.len() as u16).to_le_bytes());
    let sum = crc(&[frame.as_slice(), payload].concat());
    frame.extend(sum.to_le_bytes());
    frame.extend(payload);
    // Requests here use packet 0x00010001 and short protobuf lengths.
    let basic = b"\x0a\x10\x0a\x0cChaosConnect\x12\0";
    let mut fields = vec![
        8,
        0,
        16,
        0x81,
        0x80,
        4,
        0xb2,
        1,
        (basic.len() + frame.len() + 4) as u8,
        0x4a,
        (basic.len() + frame.len() + 2) as u8,
    ];
    fields.extend_from_slice(basic);
    fields.extend([0x12, frame.len() as u8]);
    fields.extend(frame);
    [(fields.len() as u32).to_le_bytes().as_slice(), &fields].concat()
}

#[cfg(test)]
fn request(session: &mut Session<'_, Store>, now: u64, op: u8, payload: &[u8]) -> (u8, Vec<u8>) {
    let mut frame = Vec::new();
    session.receive(now, &record(op, payload), |part| {
        frame.extend_from_slice(part)
    });
    let start = frame
        .windows(4)
        .position(|window| window == b"CCN1")
        .unwrap();
    assert_eq!(&frame[start + 4..start + 7], &[1, 1, op]);
    (frame[start + 7], frame[start + 16..].to_vec())
}

#[cfg(test)]
fn path(bytes: &[u8]) -> Vec<u8> {
    [(bytes.len() as u16).to_le_bytes().as_slice(), bytes].concat()
}

#[cfg(test)]
fn open_write(session: &mut Session<'_, Store>, now: u64, name: &[u8], length: u32) -> u8 {
    request(
        session,
        now,
        0x20,
        &[path(name), length.to_le_bytes().to_vec(), vec![0]].concat(),
    )
    .0
}

#[test]
fn the_phone_cannot_approve_or_extend_its_own_permissions() {
    let store = Store::default();
    let mut session = Session::new(store.clone(), &module, 77);
    assert_eq!(request(&mut session, 1, 0x03, &path(CATALOG)).0, 3);
    assert_eq!(request(&mut session, 2, 1, b"CCA1").0, 0);
    assert_eq!(session.pending_approval(3), Some(77));
    assert_eq!(request(&mut session, 3, 0x42, &[]).1[3], 1);
    assert_eq!(request(&mut session, 4, 0x03, &path(CATALOG)).0, 3);
    assert_eq!(request(&mut session, 4, 0x10, &path(STATUS)).0, 3);
    assert!(!session.decide(76, Some(true), 5));
    assert!(store.0.borrow().calls.is_empty());
    assert!(session.decide(77, Some(false), 6));
    assert_eq!(request(&mut session, 7, 0x03, &path(CATALOG)).0, 0);
    assert_eq!(request(&mut session, 8, 0x10, &path(STATUS)).0, 0);
    assert_eq!(
        request(&mut session, 9, 0x11, &[0, 0, 0, 0, 64, 0]).1,
        SNAPSHOT
    );
    assert_eq!(request(&mut session, 10, 0x12, &[]).0, 0);
    assert_eq!(open_write(&mut session, 20, TEMP, 9), 3);
    assert!(!session.decide(77, Some(true), 21));
    assert_eq!(request(&mut session, 22, 1, b"CCA1").0, 0);
    assert_eq!(open_write(&mut session, 23, TEMP, 9), 3);
}

#[test]
fn committed_uploads_publish_only_to_their_approved_mailbox() {
    let store = Store::default();
    let mut session = Session::new(store.clone(), &module, 81);
    request(&mut session, 1, 1, b"CCA1");
    assert!(session.decide(81, Some(true), 2));
    assert_eq!(
        open_write(
            &mut session,
            17,
            b"/data/chaos/cube.status.0123456789abcdef",
            17
        ),
        3
    );
    assert_eq!(
        open_write(
            &mut session,
            18,
            b"/data/chaos/settings.cfg.0123456789abcdef",
            9
        ),
        3
    );
    assert_eq!(open_write(&mut session, 19, TEMP, 10), 13);
    assert_eq!(open_write(&mut session, 20, TEMP, 9), 0);
    let rename = [path(TEMP), path(INCOMING)].concat();
    assert_eq!(request(&mut session, 21, 7, &rename).0, 11);
    assert_eq!(
        request(&mut session, 22, 0x21, b"\0\0\0\x01123456789").0,
        11
    );
    assert_eq!(
        request(&mut session, 23, 0x21, b"\0\0\0\x001234567890").0,
        11
    );
    assert_eq!(request(&mut session, 24, 0x21, b"\0\0\0\x00123456789").0, 0);
    assert_eq!(request(&mut session, 25, 0x22, &[0; 4]).0, 10);
    assert_eq!(open_write(&mut session, 26, TEMP, 9), 0);
    assert_eq!(request(&mut session, 26, 0x21, b"\0\0\0\x00123456789").0, 0);
    assert_eq!(
        request(&mut session, 27, 0x22, &0xcbf4_3926u32.to_le_bytes()).0,
        0
    );
    assert_eq!(
        request(
            &mut session,
            28,
            7,
            &[path(TEMP), path(b"/data/chaos/cube-sample.load")].concat()
        )
        .0,
        3
    );
    assert_eq!(request(&mut session, 29, 7, &rename).0, 0);
    assert_eq!(
        store.0.borrow().published,
        Some((Mailbox::Incoming(0), b"123456789".to_vec()))
    );
}

#[test]
fn expiry_and_disconnect_release_transfer_and_read_state() {
    let store = Store::default();
    let mut session = Session::new(store.clone(), &module, 99);
    request(&mut session, 1, 1, b"CCA1");
    assert!(!session.decide(99, Some(true), 60_001));
    assert_eq!(request(&mut session, 60_002, 0x42, &[]).1[3], 4);
    session.disconnect();
    let mut session = Session::new(store.clone(), &module, 100);
    request(&mut session, 2, 1, b"CCA1");
    assert!(session.decide(100, Some(true), 3));
    assert_eq!(request(&mut session, 4, 0x10, &path(CATALOG)).0, 0);
    assert_eq!(
        request(&mut session, 5, 0x11, &[1, 0, 0, 0, 3, 0]).1,
        b"hao"
    );
    assert_eq!(open_write(&mut session, 20, TEMP, 9), 0);
    assert!(!session.receive(15_020, &record(0x42, &[]), |_| panic!("expired")));
    assert_eq!(store.0.borrow().calls, ["stage", "close", "discard"]);
}

#[cfg(test)]
#[derive(Default)]
struct Link {
    input: std::collections::VecDeque<u8>,
    output: Vec<u8>,
    blocked: bool,
    eof: bool,
}

#[cfg(test)]
impl connect::serial::Serial for Link {
    fn read(&mut self, output: &mut [u8]) -> Result<usize, ()> {
        if self.eof {
            return Err(());
        }
        let count = output.len().min(3).min(self.input.len());
        for byte in &mut output[..count] {
            *byte = self.input.pop_front().unwrap();
        }
        Ok(count)
    }

    fn write(&mut self, bytes: &[u8]) -> Result<usize, ()> {
        if self.blocked {
            return Ok(0);
        }
        let count = bytes.len().min(7);
        self.output.extend_from_slice(&bytes[..count]);
        Ok(count)
    }
}

#[test]
fn serial_backpressure_preserves_order_and_releases_stalled_work() {
    use connect::serial::Carrier;

    let store = Store::default();
    let mut carrier = Carrier::new(store.clone(), &module);
    let mut link = Link::default();
    carrier.attach(40, 0);
    link.input.extend(record(1, b"CCA1"));
    let open = [path(TEMP), 9u32.to_le_bytes().to_vec(), vec![0]].concat();
    link.input.extend(record(0x20, &open));
    link.blocked = true;
    for now in 1..10 {
        assert!(carrier.poll(&mut link, now));
    }
    assert_eq!(link.input.len(), record(0x20, &open).len());
    assert!(carrier.decide(40, Some(true), 10));
    assert!(store.0.borrow().calls.is_empty());

    link.blocked = false;
    for now in 11..40 {
        assert!(carrier.poll(&mut link, now));
    }
    let first = u32::from_le_bytes(link.output[..4].try_into().unwrap()) as usize + 4;
    assert_eq!(
        link.output[..first]
            .windows(8)
            .find(|w| &w[..4] == b"CCN1")
            .unwrap()[6..],
        [1, 0]
    );
    assert_eq!(
        link.output[first..]
            .windows(8)
            .find(|w| &w[..4] == b"CCN1")
            .unwrap()[6..],
        [0x20, 0]
    );
    assert_eq!(store.0.borrow().calls, ["stage"]);

    link.blocked = true;
    link.input.extend(record(0x21, b"\0\0\0\x00123456789"));
    for now in 40..47 {
        assert!(carrier.poll(&mut link, now));
    }
    assert!(!carrier.poll(&mut link, 5_050));
    assert_eq!(store.0.borrow().calls, ["stage", "discard"]);
}

#[test]
fn serial_reconnect_expires_the_old_approval_and_closes_silent_links() {
    use connect::serial::Carrier;

    let store = Store::default();
    let mut carrier = Carrier::new(store.clone(), &module);
    let mut link = Link::default();
    carrier.attach(20, 0);
    link.input.extend(record(1, b"CCA1"));
    for now in 1..15 {
        assert!(carrier.poll(&mut link, now));
    }
    assert_eq!(carrier.pending_approval(15), Some(20));
    link.eof = true;
    assert!(!carrier.poll(&mut link, 16));
    assert_eq!(carrier.pending_approval(16), None);
    link = Link::default();
    carrier.attach(21, 17);
    assert!(!carrier.decide(20, Some(true), 18));
    assert!(carrier.poll(&mut link, 10_016));
    assert!(!carrier.poll(&mut link, 10_017));
    assert!(store.0.borrow().calls.is_empty());
}

#[test]
fn media_needs_a_distinct_local_grant_and_never_grants_writes() {
    let list = [path(b"/data/chaos/media"), vec![0, 0, 0, 0, 16]].concat();
    let file = path(b"/data/chaos/media/chaos-1680000000000.png");
    let mut s = Session::new(Store::default(), &module, 80);
    let hello = request(&mut s, 1, 1, b"CCA1").1;
    assert_eq!(&hello[11..], b"CUBE\x1f");
    assert_eq!(hello[7], 4);
    assert!(!s.decide_media(79, 2));
    assert!(s.decide(80, Some(true), 3));
    assert!(!s.decide_media(80, 4));
    assert_eq!(request(&mut s, 5, 2, &list).0, 3);
    assert_eq!(request(&mut s, 6, 0x10, &file).0, 3);
    s.disconnect();
    s.attach(81);
    request(&mut s, 7, 1, b"CCA1");
    assert!(s.decide_media(81, 8));
    assert_eq!(request(&mut s, 9, 0x42, &[]).1[4], 65);
    assert_eq!(request(&mut s, 10, 2, &list).0, 0);
    for limit in [0, 17, 255] {
        let mut bad = list.clone();
        *bad.last_mut().unwrap() = limit;
        assert_eq!(request(&mut s, 11, 2, &bad).0, 1);
    }
    assert_eq!(request(&mut s, 12, 3, &file).0, 0);
    assert_eq!(request(&mut s, 13, 0x10, &file).0, 0);
    assert_eq!(
        request(&mut s, 14, 0x11, &[254, 0, 0, 0, 4, 0]).1,
        [254, 255, 0, 1]
    );
    assert_eq!(open_write(&mut s, 15, TEMP, 9), 3);
    assert_eq!(request(&mut s, 16, 0x12, &[]).0, 0);
    assert_eq!(
        request(&mut s, 17, 0x10, &path(b"/data/chaos/settings.cfg")).0,
        3
    );
}

#[test]
fn first_reply_starts_in_the_same_poll_and_authority_ends_on_disconnect() {
    let mut carrier = connect::serial::Carrier::new(Store::default(), &module);
    carrier.attach(9, 0);
    let mut link = Link::default();
    link.input.extend(record(1, b"CCA1"));
    while !link.input.is_empty() {
        assert!(carrier.poll(&mut link, 1));
    }
    assert_eq!(link.output.len(), 7);
    assert!(!carrier.authorized());
    assert!(carrier.decide_media(9, 2));
    assert!(carrier.authorized());
    carrier.disconnect();
    assert!(!carrier.authorized());
}

#[test]
fn watch_can_combine_and_revoke_rights_but_the_peer_cannot() {
    use connect::grants::*;
    let mut session = Session::new(Store::default(), &module, 7);
    request(&mut session, 1, 1, b"CCA1");
    assert!(!session.set_grants(6, Some(CUBES), 2));
    assert!(!session.set_grants(7, Some(0x80), 2));
    assert!(session.set_grants(7, Some(CUBES | CAPTURES), 3));
    assert_eq!(request(&mut session, 4, 0x42, &[]).1[4], 71);
    assert_eq!(open_write(&mut session, 7, TEMP, 9), 0);
    assert!(session.set_grants(7, Some(0), 8));
    assert_eq!(request(&mut session, 9, 0x42, &[]).1[4], 0);
    assert_eq!(request(&mut session, 10, 0x21, &[0; 5]).0, 3);
    assert!(session.set_grants(7, Some(CUBES), 11));
    assert_eq!(request(&mut session, 12, 0x21, &[0; 5]).0, 11);
    assert!(session.set_grants(7, None, 13));
    assert!(!session.set_grants(7, Some(CUBES), 14));
    assert_eq!(request(&mut session, 14, 0x42, &[]).1[12], 0);
}

#[test]
fn combined_permissions_always_publish_via_the_cube_worker() {
    use connect::grants::*;
    for rights in [CUBES, CUBES | UPLOAD, CUBES | CHANGE, ENABLED] {
        let store = Store::default();
        let mut session = Session::new(store.clone(), &module, 77);
        request(&mut session, 1, 1, b"CCA1");
        assert!(session.set_grants(77, Some(rights), 2));
        for (name, dest, bytes) in [
            (
                b"/data/chaos/cube.status.request".as_slice(),
                Mailbox::StatusRequest,
                b"fedcba9876543210\n".as_slice(),
            ),
            (
                b"/data/chaos/cube-sample.stop",
                Mailbox::Stop(0),
                b"1234567890abcdef\n",
            ),
            (INCOMING, Mailbox::Incoming(0), b"123456789"),
            (
                b"/data/chaos/cube-sample.load",
                Mailbox::Load(0),
                b"1234567890abcdef\n",
            ),
        ] {
            let temp = [name, b".0123456789abcdef"].concat();
            assert_eq!(open_write(&mut session, 3, &temp, bytes.len() as u32), 0);
            assert_eq!(
                request(&mut session, 4, 0x21, &[&[0; 4][..], bytes].concat()).0,
                0
            );
            assert_eq!(
                request(&mut session, 5, 0x22, &crc(bytes).to_le_bytes()).0,
                0
            );
            assert_eq!(
                request(&mut session, 6, 7, &[path(&temp), path(name)].concat()).0,
                0
            );
            assert_eq!(
                store.0.borrow_mut().published.take(),
                Some((dest, bytes.to_vec()))
            );
        }
        assert_eq!(open_write(&mut session, 8, TEMP, 9), 0);
        assert_eq!(request(&mut session, 9, 5, &path(TEMP)).0, 0);
        assert_eq!(
            store.0.borrow().calls,
            ["stage", "stage", "stage", "stage", "stage", "discard"]
        );
    }
}

#[test]
fn file_grants_do_not_route_cube_paths_to_the_file_backend() {
    use connect::grants::*;
    let store = Store::default();
    let mut session = Session::new(store.clone(), &module, 77);
    request(&mut session, 1, 1, b"CCA1");
    assert!(session.set_grants(77, Some(UPLOAD | CHANGE), 2));
    for reserved in [
        TEMP,
        INCOMING,
        STATUS,
        b"/data/chaos/cube.status.request",
        b"/data/chaos/cube-other.load.0123456789abcdef",
    ] {
        assert_eq!(open_write(&mut session, 3, reserved, 9), 3);
    }
    assert!(store.0.borrow().calls.is_empty());
    assert_eq!(open_write(&mut session, 4, b"/data/notes.txt", 9), 0);
    assert_eq!(store.0.borrow().calls, ["ordinary file"]);
}

#[test]
fn ordinary_file_changes_work_with_no_cube_grant_and_cannot_publish_requests() {
    use connect::grants::*;
    let store = Store::default();
    let mut session = Session::new(store.clone(), &module, 77);
    request(&mut session, 1, 1, b"CCA1");
    let regular = path(b"/data/notes");
    let renamed = [regular.clone(), path(b"/data/other")].concat();
    let publish = [path(TEMP), path(INCOMING)].concat();
    assert!(session.set_grants(77, Some(UPLOAD), 2));
    assert_eq!(request(&mut session, 3, 4, &regular).0, 0);
    assert_eq!(request(&mut session, 4, 4, &path(TEMP)).0, 3);
    assert_eq!(request(&mut session, 5, 5, &regular).0, 3);
    assert_eq!(request(&mut session, 6, 7, &renamed).0, 3);
    assert!(session.set_grants(77, Some(CHANGE), 7));
    assert_eq!(request(&mut session, 8, 4, &regular).0, 3);
    assert_eq!(request(&mut session, 9, 5, &regular).0, 0);
    assert_eq!(request(&mut session, 10, 7, &renamed).0, 0);
    assert_eq!(request(&mut session, 11, 5, &path(TEMP)).0, 3);
    assert_eq!(request(&mut session, 12, 6, &path(INCOMING)).0, 3);
    assert_eq!(request(&mut session, 13, 7, &publish).0, 3);
    assert_eq!(store.0.borrow().calls, ["mkdir", "remove", "rename"]);
}

#[test]
fn cube_display_lease_follows_accepted_progress_and_drops_on_abort_or_close() {
    let mut session = Session::new(Store::default(), &module, 81);
    request(&mut session, 1, 1, b"CCA1");
    assert!(session.decide(81, Some(true), 2));
    assert_eq!(session.cube_progress(), None);
    assert_eq!(open_write(&mut session, 20, TEMP, 9), 0);
    assert_eq!(session.cube_progress(), Some(20));
    request(&mut session, 21, 0x31, b"ping");
    assert_eq!(session.cube_progress(), Some(20));
    assert_eq!(request(&mut session, 22, 0x21, b"\0\0\0\x00123456789").0, 0);
    assert_eq!(session.cube_progress(), Some(22));
    assert_eq!(request(&mut session, 23, 0x22, &0xcbf4_3926u32.to_le_bytes()).0, 0);
    assert_eq!(session.cube_progress(), None);
    request(&mut session, 24, 0x23, b"");
    assert_eq!(open_write(&mut session, 25, TEMP, 9), 0);
    request(&mut session, 26, 0x23, b"");
    assert_eq!(session.cube_progress(), None);
    assert_eq!(open_write(&mut session, 27, TEMP, 9), 0);
    session.disconnect();
    assert_eq!(session.cube_progress(), None);
}
