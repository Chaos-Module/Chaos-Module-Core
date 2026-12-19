//! Exercise the production capture projection with a bounded in-memory VFS.
#[path = "../core/src/connect/mod.rs"]
mod connect;
use connect::Error;
#[path = "../core/src/connect/media.rs"]
mod media;

const CURRENT: &[u8] = b"chaos-1790000000000.png";
const OLD: &[u8] = b"Chaos-Rec-20240229-01.gif";
const PARENT: &[u8] = b"/data/offlinelog";
const LOG: &[u8] = b"chaos-1790000000001.png";
const LINK: &[u8] = b"chaos-1790000000002.png";

mod platform {
    use super::*;
    pub const O_RDONLY: i32 = 0;
    pub mod directory {
        use super::*;
        use chaos_sdk::{DirectoryEntry, ENTRY_FILE, ENTRY_OTHER};
        use std::cell::Cell;
        thread_local! { static NEXT: Cell<usize> = const {Cell::new(0)}; }

        pub fn open_data_directory_status(
            relative: &[u8],
            distinguish: bool,
        ) -> Result<(i32, [u8; 260], usize), i32> {
            assert!(distinguish);
            if relative == b"chaos/media" {
                return Err(-2);
            }
            assert_eq!(relative, b"offlinelog");
            let mut path = [0; 260];
            path[..PARENT.len()].copy_from_slice(PARENT);
            NEXT.set(0);
            Ok((7, path, PARENT.len()))
        }

        pub fn read_entries(
            fd: i32,
            offset: u32,
            rows: &mut [DirectoryEntry],
        ) -> Result<usize, i32> {
            assert_eq!((fd, offset, rows.len()), (7, 0, 1));
            let names: &[&[u8]] = &[
                b"debug.log",
                b"phone.png",
                b"chaos-1790000000000.png.part",
                b"Chaos-Rec-20230229-01.gif",
                LINK,
                CURRENT,
                LOG,
                OLD,
            ];
            let i = NEXT.get();
            let Some(name) = names.get(i) else {
                return Ok(0);
            };
            NEXT.set(i + 1);
            let mut e = DirectoryEntry::EMPTY;
            e.name[..name.len()].copy_from_slice(name);
            e.kind = if *name == LINK {
                ENTRY_OTHER
            } else {
                ENTRY_FILE
            };
            rows[0] = e;
            Ok(1)
        }
    }

    pub mod p67_storage {
        use super::*;
        use std::cell::Cell;
        thread_local! {static POS:Cell<usize>=const {Cell::new(0)};}
        pub struct File(pub i32);
        impl File {
            pub fn open(path: &[u8], flags: i32) -> Result<Self, i32> {
                assert_eq!(flags, O_RDONLY);
                let name = path
                    .strip_prefix(PARENT)
                    .unwrap()
                    .strip_prefix(b"/")
                    .unwrap()
                    .strip_suffix(b"\0")
                    .unwrap();
                POS.set(0);
                Ok(Self(match name {
                    CURRENT => 1,
                    OLD => 2,
                    LOG => 3,
                    _ => panic!("unapproved VFS open"),
                }))
            }
            pub fn seek(&self, offset: usize, whence: u32) -> Result<usize, i32> {
                POS.set(if whence == 2 { 8196 } else { offset });
                Ok(POS.get())
            }
            pub fn read(&self, out: &mut [u8]) -> Result<(), i32> {
                let header: &[u8] = match self.0 {
                    1 => b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR",
                    2 => b"GIF89a",
                    _ => b"a log that looks like a capture",
                };
                for (i, c) in out.iter_mut().enumerate() {
                    let at = POS.get() + i;
                    *c = header.get(at).copied().unwrap_or(at as u8);
                }
                POS.set(POS.get() + out.len());
                Ok(())
            }
        }
    }
}

#[test]
fn only_completed_images_in_explicit_folders_are_visible() {
    let mut buf = [0u8; 256];
    let n = media::list(PARENT, 0, 1, &mut buf).unwrap();
    assert_eq!(&buf[..6], &[2, 0, 0, 0, 1, 0]);
    assert_eq!(&buf[7..7 + CURRENT.len()], CURRENT);
    assert_eq!(n, 6 + 10 + CURRENT.len());
    media::list(PARENT, 1, 1, &mut buf).unwrap();
    assert_eq!(&buf[..6], &[2, 0, 1, 0, 1, 0]);
    assert_eq!(&buf[7..7 + OLD.len()], OLD);
    assert_eq!(media::list(b"/data/chaos/media", 0, 16, &mut buf), Ok(6));
    assert_eq!(
        media::list(b"/data", 0, 16, &mut buf),
        Ok(6 + 10 + 5 + 10 + 10)
    );
    assert_eq!(media::list(b"/data/chaos", 0, 16, &mut buf), Ok(6 + 10 + 5));
    assert_eq!(media::list(b"/data", 0, 0, &mut buf), Err(Error::Bad));
    assert_eq!(
        media::list(b"/data", 0, 1, &mut buf[..6]),
        Err(Error::TooLarge)
    );
}

#[test]
fn traversal_symlinks_and_misnamed_logs_do_not_open() {
    for path in [
        b"/proc".as_slice(),
        b"/data/chaos/private",
        b"/data/chaos/media/..",
        b"/data/offlinelog/",
    ] {
        assert_eq!(media::stat(path), Err(Error::Access));
    }
    for bad in [
        b"../chaos-1790000000000.png".as_slice(),
        LOG,
        LINK,
        b"debug.log",
        b"Chaos-Rec-20230229-01.gif",
        b"chaos-1790000000000.png\0",
    ] {
        assert!(media::open(&[PARENT, b"/", bad].concat()).is_err());
    }
}

#[test]
fn reads_resume_at_a_verified_offset_and_stop_at_eof() {
    let path = [PARENT, b"/", CURRENT].concat();
    assert_eq!(media::stat(&path), Ok((false, 8196)));
    let mut r = media::open(&path).unwrap();
    let mut buf = [0; 8];
    assert_eq!(r.read(0, &mut buf), Ok(8));
    assert_eq!(&buf, b"\x89PNG\r\n\x1a\n");
    assert_eq!(r.read(8192, &mut buf), Ok(4));
    assert_eq!(&buf[..4], &[0, 1, 2, 3]);
    assert_eq!(r.read(8196, &mut buf), Ok(0));
    assert_eq!(r.read(8197, &mut buf), Err(Error::Bad));
}
