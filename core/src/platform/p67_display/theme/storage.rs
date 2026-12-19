//! Compatible eight-slot catalog and restart preferences. The caller supplies
//! a catalog kind and a slot, never an arbitrary user-supplied path.
use super::platform;
use platform::native_modules as fs;
type Names = [[u8; 13]; 8];
const LIST: [&[u8]; 2] = [
    b"/data/chaos/font/index.txt\0",
    b"/data/chaos/icons/index.txt\0",
];
const TMP: [&[u8]; 2] = [
    b"/data/chaos/font/index.chaos-new\0",
    b"/data/chaos/icons/index.chaos-new\0",
];
const PREF: &[u8] = b"/data/chaos/theme.v2\0";
const STAGE: &[u8] = b"/data/chaos/theme.v2.new\0";
pub(in crate::platform::p67_display) unsafe fn read(path: &[u8], buf: &mut [u8], exact: bool) -> Result<(), i32> {
    if path.last() != Some(&0) {
        return Err(-22);
    }
    let fd = platform::fs_open(
        path.as_ptr(),
        platform::O_RDONLY | crate::generated_symbols::FS_O_NOFOLLOW,
        0,
    );
    if fd < 0 {
        return Err(if fs::missing_file(fd) { -2 } else { -5 });
    }
    let mut n = 0;
    while n < buf.len() {
        let got = platform::fs_read(fd, buf.as_mut_ptr().add(n).cast(), (buf.len() - n) as u32);
        if got <= 0 || got as usize > buf.len() - n {
            break;
        }
        n += got as usize;
    }
    let mut b = 0u8;
    let ok =
        n == buf.len() && (!exact || platform::fs_read(fd, (&mut b as *mut u8).cast(), 1) == 0);
    if platform::fs_close(fd) == 0 && ok {
        Ok(())
    } else {
        Err(-5)
    }
}
pub(in crate::platform::p67_display) unsafe fn commit(path: &[u8], tmp: &[u8], data: &[u8]) -> Result<(), i32> {
    let flags = platform::O_WRONLY
        | platform::O_CREAT
        | platform::O_TRUNC
        | crate::generated_symbols::FS_O_NOFOLLOW;
    let fd = platform::fs_open(tmp.as_ptr(), flags, 0o600);
    if fd < 0 {
        return Err(-5);
    }
    let done = crate::io::fs_write_all(fd, data);
    let mut check = [0; 128];
    if platform::fs_close(fd) != 0
        || !done
        || read(tmp, &mut check[..data.len()], true).is_err()
        || &check[..data.len()] != data
        || !fs::rename_path(tmp, path)
    {
        fs::unlink_if_present(tmp);
        return Err(-5);
    }
    Ok(())
}
pub(super) struct Catalog {
    pub names: Names,
    bytes: [u8; 128],
    rows: [usize; 8],
}
impl Catalog {
    pub unsafe fn load(kind: usize) -> Result<Self, i32> {
        let mut c = Self {
            names: [[0; 13]; 8],
            bytes: [32; 128],
            rows: [8; 8],
        };
        match read(LIST[kind], &mut c.bytes, true) {
            Err(-2) => return Ok(c),
            r => r?,
        }
        for (row, line) in c.bytes.chunks_exact(16).enumerate() {
            if line.iter().all(|v| matches!(v, 0 | 10 | 13 | 32)) {
                continue;
            }
            if line[0] != b'0' || !(b'1'..=b'8').contains(&line[1]) || line[2] != 32 {
                return Err(-22);
            }
            let i = (line[1] - b'1') as usize;
            if c.rows[i] != 8 {
                return Err(-22);
            }
            let val = &line[3..15];
            let n = val.iter().rposition(|&b| b != 0 && b != 32).ok_or(-22)? + 1;
            let name = core::str::from_utf8(&val[..n]).map_err(|_| -22)?;
            if name.chars().any(char::is_control) {
                return Err(-22);
            }
            c.names[i][..n].copy_from_slice(&val[..n]);
            c.rows[i] = row;
        }
        Ok(c)
    }
    pub unsafe fn remove(mut self, kind: usize, slot: u8) -> Result<(), i32> {
        let row = self.rows[(slot - 1) as usize];
        if row >= 8 {
            return Err(-2);
        }
        self.bytes[row * 16..row * 16 + 16].fill(32);
        // Move the old file/directory aside before publishing the empty slot.
        // A failed index commit leaves the original selection installable.
        let mut file = [0; 96];
        let name = path(kind, slot, b"", &mut file);
        let mut hold = [0; 96];
        let stage = path(kind, slot, b".remove", &mut hold);
        if exists(stage, kind) {
            return Err(-16);
        }
        let moved = fs::rename_path(name, stage);
        if !moved && !fs::missing_file(-1) {
            return Err(-5);
        }
        if let Err(e) = commit(LIST[kind], TMP[kind], &self.bytes) {
            if moved {
                fs::rename_path(stage, name);
            }
            return Err(e);
        }
        if moved && kind == 0 && !fs::unlink_if_present(stage) {
            return Err(-5);
        }
        if moved && kind == 1 {
            super::icons::retire(slot);
        }
        Ok(())
    }

    pub(super) fn raw(&self) -> [u8; 128] {
        self.bytes
    }

    /// Reserve a previously empty row for a new package. The caller publishes
    /// the moved payload before committing this exact 128-byte catalog.
    pub(super) unsafe fn reserve(&mut self, name: &[u8]) -> Result<u8, i32> {
        if !(1..=12).contains(&name.len()) || name.iter().any(|&b| !(32..127).contains(&b)) {
            return Err(-22);
        }
        if self.names.iter().any(|row| row.starts_with(name) && row[name.len()] == 0) {
            return Err(-17);
        }
        let row = self
            .bytes
            .chunks_exact(16)
            .position(|line| line.iter().all(|&b| matches!(b, 0 | 10 | 13 | 32)))
            .ok_or(-28)?;
        let slot = (1..=8)
            .find(|&candidate| self.rows[candidate - 1] == 8)
            .ok_or(-28)?;
        let line = &mut self.bytes[row * 16..row * 16 + 16];
        line.fill(32);
        line[0] = b'0';
        line[1] = b'0' + slot as u8;
        line[2] = b' ';
        line[3..3 + name.len()].copy_from_slice(name);
        line[15] = b'\n';
        self.rows[slot - 1] = row;
        self.names[slot - 1] = [0; 13];
        self.names[slot - 1][..name.len()].copy_from_slice(name);
        Ok(slot as u8)
    }

    pub(super) unsafe fn publish(self, kind: usize) -> Result<(), i32> {
        commit(LIST[kind], TMP[kind], &self.bytes)
    }
}
unsafe fn exists(path: &[u8], kind: usize) -> bool {
    if kind == 1 {
        return platform::directory::directory_exists(path) != Some(false);
    }
    let f = platform::fs_open(
        path.as_ptr(),
        platform::O_RDONLY | crate::generated_symbols::FS_O_NOFOLLOW,
        0,
    );
    if f < 0 {
        return !fs::missing_file(f);
    }
    platform::fs_close(f);
    true
}
pub(super) fn path<'a>(kind: usize, slot: u8, suffix: &[u8], out: &'a mut [u8; 96]) -> &'a [u8] {
    let prefix = if kind == 0 {
        b"/data/chaos/font/st".as_slice()
    } else {
        b"/data/chaos/icons/0"
    };
    let n = prefix.len();
    out[..n].copy_from_slice(prefix);
    out[n] = b'0' + slot;
    let mut n = n + 1;
    if kind == 0 {
        out[n..n + 4].copy_from_slice(b".ttf");
        n += 4
    }
    out[n..n + suffix.len()].copy_from_slice(suffix);
    n += suffix.len();
    out[n] = 0;
    &out[..=n]
}
fn hash(data: &[u8]) -> u32 {
    data.iter()
        .fold(2166136261, |h, b| (h ^ *b as u32).wrapping_mul(16777619))
}
#[derive(Clone, Copy)]
pub(super) struct Pref {
    pub flags: u8,
    pub slots: [u8; 2],
    pub app: u8,
}
impl Pref {
    pub const DEFAULT: Self = Self {
        flags: 7,
        slots: [0; 2],
        app: 0, // 默认原版图标，不动态
    };
    pub unsafe fn load() -> Self {
        Self::load_checked().unwrap_or(Self {
            flags: 0,
            ..Self::DEFAULT
        })
    }
    /// A partial update must never replace unreadable settings with defaults.
    pub unsafe fn load_checked() -> Result<Self, i32> {
        let mut raw = [0; 16];
        match read(PREF, &mut raw, true) {
            Ok(())
                if &raw[..4] == b"CTH2"
                    && raw[4] <= 7
                    && raw[5] <= 8
                    && raw[6] <= 8
                    && raw[7] <= 3
                    && raw[12..] == hash(&raw[..12]).to_le_bytes() =>
            {
                return Ok(Self {
                    flags: raw[4],
                    slots: [raw[5], raw[6]],
                    app: raw[7],
                })
            }
            Err(-2) => (),
            Ok(()) => return Err(-22),
            Err(error) => return Err(error),
        }
        let mut out = Self::DEFAULT;
        let mut gen = None;
        for name in [
            b"/data/chaos/beautify-a.dat\0",
            b"/data/chaos/beautify-b.dat\0",
        ] {
            if read(name, &mut raw, true).is_err()
                || &raw[..4] != b"CBR1"
                || raw[4] > 1
                || raw[7] != 0
                || (raw[5] > 8 && raw[5] != 255)
                || raw[6] > 8
                || raw[12..] != hash(&raw[..12]).to_le_bytes()
            {
                continue;
            }
            let g = u32::from_le_bytes(raw[8..12].try_into().unwrap());
            if gen.is_none_or(|old| g.wrapping_sub(old) as i32 > 0) {
                gen = Some(g);
                out.flags = 4 | raw[4] * 3;
                out.slots = [if raw[5] == 255 { 0 } else { raw[5] }, raw[6]];
            }
        }
        if read(b"/data/chaos/app-icon.cfg\0", &mut raw[..5], true).is_ok()
            && &raw[..4] == b"AIC2"
            && raw[4] < 4
        {
            out.app = raw[4]
        }
        Ok(out)
    }
    pub unsafe fn save(self) -> Result<(), i32> {
        let mut data = [0; 16];
        data[..4].copy_from_slice(b"CTH2");
        data[4..8].copy_from_slice(&[self.flags, self.slots[0], self.slots[1], self.app]);
        let sum = hash(&data[..12]);
        data[12..].copy_from_slice(&sum.to_le_bytes());
        commit(PREF, STAGE, &data)
    }
}
