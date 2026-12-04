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
    let model_ok=crate::platform::runtime_model(&mut info.model);
    let firmware_ok=crate::platform::runtime_property(b"ro.build.version\0",&mut info.firmware);
    for (ok, output) in [(model_ok, &mut info.model),(firmware_ok,&mut info.firmware)] {
        if !ok {
            let fallback="读取失败\0".as_bytes();
            output.fill(0);
            output[..fallback.len()].copy_from_slice(fallback);
        }
    }
    info
}
