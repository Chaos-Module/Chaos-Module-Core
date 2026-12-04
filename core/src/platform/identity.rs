//! Resolve a missing model property only for the verified target build.
use crate::generated_identity::{DEVICE_NAME,FIRMWARE_VERSION,FIRMWARE_BUILD};

pub fn read_model(read:fn(&[u8],&mut[u8;256])->bool,output:&mut[u8;256])->bool {
    if read(b"ro.product.model\0",output) { return true; }
    output.fill(0);
    let mut version=[0;256];
    let mut build=[0;256];
    if !read(b"ro.build.version\0",&mut version)
        || !read(b"ro.build.customer_version\0",&mut build)
        || version.get(..FIRMWARE_VERSION.len())!=Some(FIRMWARE_VERSION)
        || build.get(..FIRMWARE_BUILD.len())!=Some(FIRMWARE_BUILD) {
        return false;
    }
    output[..DEVICE_NAME.len()].copy_from_slice(DEVICE_NAME);
    true
}
