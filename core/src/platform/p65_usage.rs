//! The .031 procfs usage walk can block the display task on a non-data mount.
//! Ask the same VFS service as the stock storage page for /data only. Keep
//! the read-only sampler contract, including units and exact mount name.
use core::mem;

#[repr(C, align(8))]
#[derive(Default)]
struct StatFs {
    kind: u32,
    name_len: u32,
    block_size: u32,
    spare: u32,
    blocks: u64,
    free: u64,
    available: u64,
    rest: [u64; 3],
}
const _: () = {
    assert!(mem::size_of::<StatFs>() == 64);
    assert!(mem::offset_of!(StatFs, blocks) == 16);
    assert!(mem::offset_of!(StatFs, available) == 32);
};

fn record(stats: &StatFs, out: &mut [u8]) -> Option<usize> {
    if stats.block_size == 0 || stats.blocks == 0 || stats.available > stats.blocks {
        return None;
    }
    let kib = |blocks| {
        let bytes = u64::from(u32::try_from(blocks).ok()?) * u64::from(stats.block_size);
        u32::try_from(bytes >> 10).ok()
    };
    let total = kib(stats.blocks)?;
    let available = kib(stats.available)?;
    if total == 0 { return None; }
    let mut n = 0;
    let mut put = |bytes: &[u8]| {
        out.get_mut(n..n + bytes.len())?.copy_from_slice(bytes);
        n += bytes.len();
        Some(())
    };
    put(b"statfs ")?;
    for mut value in [total, total - available, available] {
        let mut digits = [0; 10];
        let mut p = digits.len();
        loop {
            p -= 1;
            digits[p] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 { break; }
        }
        put(&digits[p..])?;
        put(b"K ")?;
    }
    put(b"/data\n")?;
    Some(n)
}

/// The sampler has already validated the caller's writable buffer.
#[cfg(not(test))]
pub(crate) unsafe fn read(entry: usize, output: *mut u8, capacity: u32) -> i32 {
    let statfs: unsafe extern "C" fn(*const u8, *mut StatFs) -> i32 = mem::transmute(entry);
    let mut stats = StatFs::default();
    if statfs(b"/data\0".as_ptr(), &mut stats) != 0 {
        return -5;
    }
    record(&stats, core::slice::from_raw_parts_mut(output, capacity as usize))
        .map_or(-5, |len| len as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_mount_record() {
        let mut bytes = [0; 80];
        let mut stats = StatFs { block_size: 2048, blocks: 131072, available: 1234, ..Default::default() };
        let n = record(&stats, &mut bytes).unwrap();
        assert_eq!(&bytes[..n], b"statfs 262144K 259676K 2468K /data\n");
        assert_eq!(record(&stats, &mut bytes[..n-1]), None);
        stats.available = stats.blocks + 1;
        assert_eq!(record(&stats, &mut bytes), None);
        stats.blocks = u64::MAX;
        assert_eq!(record(&stats, &mut bytes), None);
    }
}
