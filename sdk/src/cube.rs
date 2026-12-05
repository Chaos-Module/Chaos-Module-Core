//! Optional extensions for the Cube CBA1 contract hosted by Chaos Core.

/// Opt in through the descriptor's page count. The lower 30 bits count pages.
pub const RESOURCE_SAMPLER_FLAG: u32 = 1 << 30;
/// The same optional host extension now supports explicit home card registration.
pub const HOME_CARDS_FLAG:u32=RESOURCE_SAMPLER_FLAG;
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


/// Optional activation-table tail after register_resource_sampler (offset 24
/// on ARM32). Opt in with RESOURCE_SAMPLER_FLAG and check host.size >= 28.
/// The host copies definitions at activation; callbacks remain resident until
/// successful stop. No module allocation or Rust layout crosses the boundary.
pub const MAX_HOME_CARDS:usize=8;
pub const HOME_TEXT_BYTES:usize=64;
#[repr(C)]
#[derive(Clone,Copy)]
pub struct HomeCardValue {
    pub text:[u8;HOME_TEXT_BYTES],
    /// -1 = unavailable; otherwise 0..=100. Ignored by cards without a bar.
    pub percent:i32,
}
impl HomeCardValue {
    pub const EMPTY:Self=Self {text:[0;HOME_TEXT_BYTES],percent:-1};
}
pub type RefreshHomeCard=unsafe extern "C" fn(u32,ReadResource,*mut HomeCardValue)->i32;
#[repr(C)]
#[derive(Clone,Copy)]
pub struct HomeCard {
    pub size:u32,
    pub key:u32,
    /// NUL-terminated UTF-8 title copied by Core; max 63 bytes.
    pub title:[u8;HOME_TEXT_BYTES],
    /// 0 = text readout, 1 = readout with progress. Other values rejected.
    pub progress:u32,
    pub refresh:Option<RefreshHomeCard>,
}
pub type RegisterHomeCards=unsafe extern "C" fn(u32,*const HomeCard,u32)->i32;
/// Full optional home host table. Check size/ABI before reading its tail.
#[repr(C)]
pub struct HomeHostApi {
    pub size:u32,
    pub abi:u32,
    pub owner:u32,
    pub open_page:extern "C" fn(u32,u32)->i32,
    pub redraw:extern "C" fn(u32),
    pub register_resource_sampler:Option<RegisterResourceSampler>,
    pub register_home_cards:Option<RegisterHomeCards>,
}
#[cfg(target_pointer_width="32")]
const _:()={
    assert!(core::mem::size_of::<HomeHostApi>()==28);
    assert!(core::mem::offset_of!(HomeHostApi,register_home_cards)==24);
    assert!(core::mem::size_of::<HomeCard>()==80);
    assert!(core::mem::size_of::<HomeCardValue>()==68);
};
