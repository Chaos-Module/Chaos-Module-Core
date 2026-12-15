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
    matches_cells(read, REQUIRE_BUILD_IDENTITY)
}

fn matches_cells(read: impl Fn(usize) -> u8, require_build: bool) -> bool {
    use crate::generated_identity::{BOOT_BUILD_ADDRESS, BOOT_TERMINATOR, BOOT_VERSION_ADDRESS};
    let matches = |address: usize, expected: &[u8]| {
        expected.iter().enumerate().all(|(offset, &byte)| {
            // The generated values are C strings even when flash records end in LF.
            let expected_byte = if byte == 0 { BOOT_TERMINATOR } else { byte };
            read(address + offset) == expected_byte
        })
    };
    matches(BOOT_VERSION_ADDRESS, FIRMWARE_VERSION)
        && (!require_build || matches(BOOT_BUILD_ADDRESS, FIRMWARE_BUILD))
}

fn read_cell(address: usize) -> u8 {
    unsafe { core::ptr::read_volatile(address as *const u8) }
}

pub fn boot_target_matches() -> bool {
    matches_boot_identity(read_cell)
}

/// ChaosConnect also requires the full Build on version-only boot targets.
pub fn exact_boot_target_matches() -> bool {
    matches_cells(read_cell, true)
}
