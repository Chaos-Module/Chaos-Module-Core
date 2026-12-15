//! Resolve identity using the selected target's configured runtime policy.
use crate::generated_identity::{DEVICE_NAME,FIRMWARE_VERSION,FIRMWARE_BUILD,REQUIRE_BUILD_IDENTITY};

pub fn read_model(read:fn(&[u8],&mut[u8;256])->bool,output:&mut[u8;256])->bool {
    if read(b"ro.product.model\0",output) { return true; }
    output.fill(0);
    let mut version=[0;256];
    let mut build=[0;256];
    if !read(b"ro.build.version\0",&mut version)
        || version.get(..FIRMWARE_VERSION.len())!=Some(FIRMWARE_VERSION)
        || (REQUIRE_BUILD_IDENTITY && (!read(crate::generated_identity::BUILD_PROPERTY,&mut build)
            || build.get(..FIRMWARE_BUILD.len())!=Some(FIRMWARE_BUILD))) {
        return false;
    }
    output[..DEVICE_NAME.len()].copy_from_slice(DEVICE_NAME);
    true
}

/// Read only the selected target's immutable identity cells. No firmware API or
/// heap access is allowed until this succeeds (manual and boot-time loading).
pub fn matches_boot_identity(read: impl Fn(usize) -> u8) -> bool {
    use crate::generated_identity::{BOOT_VERSION_ADDRESS, BOOT_BUILD_ADDRESS, BOOT_TERMINATOR};
    for (address, expected) in [(BOOT_VERSION_ADDRESS, FIRMWARE_VERSION),
                                (BOOT_BUILD_ADDRESS, FIRMWARE_BUILD)] {
        if address == BOOT_BUILD_ADDRESS && !REQUIRE_BUILD_IDENTITY { continue; }
        for (offset, byte) in expected.iter().enumerate() {
            // Property values stay C strings even when the flash record ends in LF.
            let expected_byte = if *byte == 0 { BOOT_TERMINATOR } else { *byte };
            if read(address + offset) != expected_byte { return false; }
        }
    }
    true
}

pub fn boot_target_matches() -> bool {
    matches_boot_identity(|address| unsafe { core::ptr::read_volatile(address as *const u8) })
}
