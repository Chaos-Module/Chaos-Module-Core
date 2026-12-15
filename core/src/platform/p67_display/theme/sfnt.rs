//! Check the table directory before the native font factory sees a slot.
//! An interrupted old delivery can leave a complete header and a short body.
use super::play::File;

const REQUIRED: [(&[u8; 4], u32); 6] = [
    (b"head", 54),
    (b"maxp", 6),
    (b"hhea", 36),
    (b"hmtx", 4),
    (b"cmap", 4),
    (b"glyf", 1),
];

pub(super) unsafe fn check(path: &[u8]) -> Result<(), i32> {
    let file = File::open(path)?;
    let len = file.len()?;
    if !(12..=32 * 1024 * 1024).contains(&len) {
        return Err(-22);
    }
    let mut head = [0u8; 12];
    file.read(0, &mut head)?;
    let count = u16::from_be_bytes([head[4], head[5]]) as usize;
    if !matches!(&head[..4], b"\x00\x01\x00\x00" | b"OTTO" | b"true")
        || !(6..=256).contains(&count)
        || 12 + 16 * count > len
    {
        return Err(-22);
    }
    let mut mask = 0u8;
    let mut buf = [0u8; 128];
    for i in (0..count).step_by(8) {
        let rows = &mut buf[..16 * (count - i).min(8)];
        file.read(12 + i * 16, rows)?;
        for row in rows.chunks_exact(16) {
            let tag = &row[..4];
            let start = u32::from_be_bytes(row[8..12].try_into().unwrap()) as usize;
            let size = u32::from_be_bytes(row[12..16].try_into().unwrap());
            if start < 12 + count * 16
                || start > len
                || start & 3 != 0
                || size as usize > len - start
            {
                return Err(-22);
            }
            for (idx, (name, minimum)) in REQUIRED.iter().enumerate() {
                if tag == *name || (*name == b"glyf" && matches!(tag, b"CFF " | b"CFF2")) {
                    if size < *minimum || mask & (1 << idx) != 0 {
                        return Err(-22);
                    }
                    mask |= 1 << idx;
                }
            }
        }
    }
    if mask == 0x3f {
        Ok(())
    } else {
        Err(-22)
    }
}
