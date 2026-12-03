//! Host regression for the production metric registry and display units.
#![allow(dead_code)]
mod io {
    pub unsafe fn chaos_fs_read(_: *const u8, _: *mut u8, _: u32) -> i32 { unreachable!() }
    pub unsafe fn fs_write_file(_: *const u8, _: &[u8]) -> bool { unreachable!() }
}
#[path = "../core/src/metrics.rs"] mod metrics;

#[test]
fn samples_keep_cpu_precision_and_capacity_units_and_reject_invalid_values() {
    unsafe { metrics::chaos_resource_publish_v1(675, 48*1024, 128*1024, 800*1024, 1024*1024); }
    let snap = metrics::snapshot();
    assert_eq!(snap.cpu_tenths, Some(675));
    assert_eq!(snap.memory_kib, Some((49152,131072)));
    assert_eq!(snap.storage_kib, Some((819200,1048576)));
    assert_eq!(metrics::format_percent(&mut [0;8], 675), Some(b"67.5%\0".as_slice()));
    assert_eq!(metrics::format_percent(&mut [0;8], 1000), Some(b"100.0%\0".as_slice()));
    assert_eq!(metrics::format_usage(&mut [0;24], 49152, 131072), b"48.0M/128.0M\0");
    assert_eq!(metrics::format_usage(&mut [0;24], 0, 512), b"0K/512K\0");
    assert!(metrics::format_usage(&mut [0;24], u32::MAX, u32::MAX).len() <= 24);
    unsafe { metrics::chaos_resource_publish_v1(-1, 0, 0, 9, 8); }
    let snap = metrics::snapshot();
    assert_eq!(snap.cpu_tenths, None);
    assert_eq!(snap.memory_kib, None);
    assert_eq!(snap.storage_kib, None);
}
