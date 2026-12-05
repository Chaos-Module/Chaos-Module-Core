//! Optional extensions for the Cube CBA1 contract hosted by Chaos Core.

/// Opt in through the descriptor's page count. The lower 30 bits count pages.
pub const RESOURCE_SAMPLER_FLAG: u32 = 1 << 30;
pub const CPU_USAGE: u32 = 1;
pub const USER_MEMORY: u32 = 2;
pub const DATA_STORAGE: u32 = 3;

#[repr(C)]
pub struct ResourceSample {
    pub cpu_tenths: i32,
    pub memory_used_kib: u32,
    pub memory_total_kib: u32,
    pub storage_used_kib: u32,
    pub storage_total_kib: u32,
}

impl ResourceSample {
    pub const UNAVAILABLE: Self = Self {
        cpu_tenths: -1,
        memory_used_kib: 0,
        memory_total_kib: 0,
        storage_used_kib: 0,
        storage_total_kib: 0,
    };
}

/// Read a selected statistic. Returns a byte count or a negative status.
/// Available only while the sampler is running. Capacity is 1..=1024.
pub type ReadResource = unsafe extern "C" fn(u32, *mut u8, u32) -> i32;
pub type SampleResources = unsafe extern "C" fn(ReadResource, *mut ResourceSample) -> i32;
pub type RegisterResourceSampler = extern "C" fn(u32, Option<SampleResources>) -> i32;
