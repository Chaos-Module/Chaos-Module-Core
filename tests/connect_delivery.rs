//! Exercise the production receiver with a checked staging filesystem.
#![allow(dead_code)]
extern crate self as chaos_sdk;
pub const ENTRY_DIRECTORY: u8 = 1;
#[derive(Clone, Copy)]
pub struct DirectoryEntry {
    kind: u8,
}
impl DirectoryEntry {
    const EMPTY: Self = Self { kind: 0 };
    fn name_bytes(&self) -> Option<&[u8]> {
        None
    }
}
#[derive(Debug, PartialEq)]
enum Error {
    Bad,
    Busy,
    TooLarge,
    Sequence,
    Io,
    Crc,
    Access,
    NotFound,
    Exists,
}
mod generated_symbols {
    pub const FS_O_NOFOLLOW: i32 = 8;
}
mod io {
    pub fn fs_write_all(fd: i32, b: &[u8]) -> bool {
        assert_eq!(fd, 7);
        !b.is_empty()
    }
}
mod platform {
    pub const O_WRONLY: i32 = 1;
    pub const O_CREAT: i32 = 2;
    pub const O_TRUNC: i32 = 4;
    pub fn fs_open(_: *const u8, flags: i32, _: i32) -> i32 {
        assert_eq!(flags, 15);
        7
    }
    pub fn fs_close(fd: i32) -> i32 {
        assert_eq!(fd, 7);
        0
    }
    pub mod directory {
        pub fn ensure_directory(_: &[u8]) -> bool {
            true
        }
        pub fn directory_exists(_: &[u8]) -> Option<bool> {
            Some(false)
        }
        pub fn remove_empty_directory(_: &[u8]) {}
        pub fn read_cube_directory(_: &[u8], _: u32, _: &mut [crate::DirectoryEntry]) -> i32 {
            0
        }
    }
    pub mod native_modules {
        pub fn unlink_if_present(_: &[u8]) {}
    }
    pub mod p67_display {
        pub mod theme {
            pub fn delivery_catalog(_: u8) -> Result<[u8; 128], i32> {
                Ok([0; 128])
            }
            fn exact_path(path: &[u8]) {
                assert_eq!(
                    std::ffi::CStr::from_bytes_until_nul(path)
                        .unwrap()
                        .to_bytes(),
                    b"/data/chaos/.ccnp-stage/font.ttf"
                );
            }
            pub fn validate_delivery_file(kind: u8, name: &[u8], path: &[u8]) -> Result<(), i32> {
                assert_eq!(kind, 1);
                assert_eq!(name, b"font.ttf");
                exact_path(path);
                Ok(())
            }
            pub fn publish_delivery(
                kind: u8,
                _: &[u8],
                source: &[u8],
                count: u16,
                valid: bool,
                _: [u8; 128],
            ) -> Result<(), i32> {
                assert_eq!((kind, count, valid), (1, 1, true));
                exact_path(source);
                Ok(())
            }
        }
    }
}
#[path = "../core/src/connect/delivery.rs"]
mod receiver;
mod tests {
    use super::{receiver::Transaction, Error};
    const CHUNK: usize = 2048;
    fn crc_update(mut crc: u32, bytes: &[u8]) -> u32 {
        for b in bytes {
            crc ^= *b as u32;
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb88320u32.wrapping_mul(crc & 1));
            }
        }
        crc
    }
    #[test]
    fn short_font_tail_keeps_offsets_crc_and_publish_path() {
        for tail in 1..=4 {
            let bytes = vec![42; CHUNK + tail];
            let size = (bytes.len() as u32).to_le_bytes();
            let mut begin = vec![1, 1, b'A', 1, 0];
            begin.extend(size);
            let mut file = b"\x08\x00font.ttf".to_vec();
            file.extend(size);
            file.extend((!crc_update(!0, &bytes)).to_le_bytes());
            let crc = !crc_update(crc_update(crc_update(!0, &begin), &file), &bytes);
            begin.extend(crc.to_le_bytes());
            unsafe {
                let mut tx = Transaction::begin(3, &begin).unwrap();
                tx.open_file(&file).unwrap();
                assert_eq!(tx.write(&[0; 4]), Err(Error::Bad));
                assert_eq!(tx.write(&[0; CHUNK + 5]), Err(Error::Bad));
                for (index, chunk) in bytes.chunks(CHUNK).enumerate() {
                    let mut frame = ((index * CHUNK) as u32).to_le_bytes().to_vec();
                    frame.extend(chunk);
                    tx.write(&frame).unwrap();
                    assert_eq!(tx.write(&frame), Err(Error::Sequence));
                }
                tx.end_file().unwrap();
                assert_eq!(
                    tx.commit().unwrap(),
                    (3, 6, bytes.len() as u32, bytes.len() as u32)
                );
            }
        }
    }
}
