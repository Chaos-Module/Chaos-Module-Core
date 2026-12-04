//! Core-owned package metadata. Device properties are supplied by Platform.
pub const VERSION: &[u8] = concat!("V", env!("CARGO_PKG_VERSION"), "\0").as_bytes();
include!(concat!(env!("OUT_DIR"), "/build_info.rs"));

pub const CONTRIBUTORS: [&[u8]; 5] = [
    "@IKUN_CXKPRO\0".as_bytes(), "@文华逸洋\0".as_bytes(),
    "@谦虚的海鸥\0".as_bytes(), b"@lhy\0", "@无源流沙\0".as_bytes(),
];

pub struct RuntimeInfo {
    pub model: [u8;256],
    pub firmware: [u8;256],
}

pub fn runtime_info() -> RuntimeInfo {
    let mut info=RuntimeInfo { model:[0;256], firmware:[0;256] };
    for (key, output) in [(b"ro.product.model\0".as_slice(), &mut info.model),
                           (b"ro.build.version\0".as_slice(), &mut info.firmware)] {
        if !crate::platform::runtime_property(key,output) {
            let fallback="读取失败\0".as_bytes();
            output.fill(0);
            output[..fallback.len()].copy_from_slice(fallback);
        }
    }
    info
}
