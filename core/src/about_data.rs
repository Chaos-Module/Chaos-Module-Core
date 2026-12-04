//! Core-owned package metadata. Device properties are supplied by Platform.
pub const VERSION: &[u8] = concat!("V", env!("CARGO_PKG_VERSION"), "\0").as_bytes();
include!(concat!(env!("OUT_DIR"), "/build_info.rs"));

pub const CONTRIBUTORS: [&[u8]; 5] = [
    "@IKUN_CXKPRO\0".as_bytes(), "@文华逸洋\0".as_bytes(),
    "@谦虚的海鸥\0".as_bytes(), b"@lhy\0", "@无源流沙\0".as_bytes(),
];
