//! Independent More and Home orders. Keys are exact manifest IDs plus the
//! optional module-owned readout key. No transient Cube index goes to disk.
pub(super) const CAPACITY: usize = 128;
const SLOT: usize = 40;
const PREFIX: usize = 12;
const OFF: u8 = u8::MAX;
pub(super) const MAX_BYTES: usize = PREFIX + CAPACITY * SLOT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Key {
    pub id: [u8; 32],
    pub readout: Option<u32>,
}
impl Key {
    pub fn new(id: &[u8], readout: Option<u32>) -> Option<Self> {
        let raw = id.strip_suffix(&[0])?;
        if raw.len() > 31
            || !raw.first()?.is_ascii_lowercase()
            || !raw
                .iter()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
        {
            return None;
        }
        let mut key = Self {
            id: [0; 32],
            readout,
        };
        key.id[..raw.len()].copy_from_slice(raw);
        Some(key)
    }
    pub fn module(&self) -> &[u8] {
        &self.id[..=self.id.iter().position(|b| *b == 0).unwrap_or(31)]
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub key: Key,
    pub hidden: bool,
    // Unpin returns an automatically hidden card to More. A user-initiated
    // hide survives unpinning, even after a restart.
    automatic: bool,
    rank: u8,
}
impl Entry {
    const EMPTY: Self = Self {
        key: Key {
            id: [0; 32],
            readout: None,
        },
        hidden: false,
        automatic: false,
        rank: OFF,
    };
    pub fn pinned(self) -> bool {
        self.rank != OFF
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edit {
    Hide(bool),
    Pin(bool),
    Move { to: usize, home: bool },
}
pub(super) struct Order {
    slots: [Entry; CAPACITY],
    len: usize,
    homes: u8,
}
impl Order {
    pub const EMPTY: Self = Self {
        slots: [Entry::EMPTY; CAPACITY],
        len: 0,
        homes: 0,
    };
    pub fn entries(&self) -> &[Entry] {
        &self.slots[..self.len]
    }
    pub fn home(&self) -> impl Iterator<Item = (usize, Entry)> + '_ {
        (0..self.homes).filter_map(|n| {
            self.entries()
                .iter()
                .copied()
                .enumerate()
                .find(|(_, e)| e.rank == n)
        })
    }
    pub fn find(&self, k: Key) -> Option<usize> {
        self.entries().iter().position(|v| v.key == k)
    }
    pub fn ensure(&mut self, k: Key) -> Option<usize> {
        if let Some(i) = self.find(k) {
            return Some(i);
        }
        if self.len == CAPACITY {
            return None;
        }
        let i = self.len;
        self.slots[i] = Entry {
            key: k,
            ..Entry::EMPTY
        };
        self.len += 1;
        if k.readout.is_some() {
            self.slots[i].rank = self.homes;
            self.homes += 1;
        }
        Some(i)
    }
    fn remove_rank(&mut self, i: usize) {
        let rank = self.slots[i].rank;
        if rank == OFF {
            return;
        }
        for entry in &mut self.slots[..self.len] {
            if entry.rank != OFF && entry.rank > rank {
                entry.rank -= 1;
            }
        }
        self.homes -= 1;
        self.slots[i].rank = OFF;
    }
    /// Keep disabled packages in their previous places. Only purge IDs
    /// excluded from this build if the bounded registry is actually full.
    pub fn prune(&mut self, present: impl Fn(&Key) -> bool) {
        for i in (0..self.len).rev() {
            if !present(&self.slots[i].key) {
                self.remove_rank(i);
                self.slots.copy_within(i + 1..self.len, i);
                self.len -= 1;
            }
        }
    }
    pub fn apply(&mut self, i: usize, edit: Edit) -> bool {
        let Some(src) = self.entries().get(i).copied() else {
            return false;
        };
        match edit {
            Edit::Hide(hide) if src.key.readout.is_none() && src.hidden != hide => {
                self.slots[i].hidden = hide;
                self.slots[i].automatic = false;
            }
            Edit::Pin(pin) if src.key.readout.is_none() && src.pinned() != pin => {
                if pin {
                    if src.hidden {
                        return false;
                    }
                    self.slots[i].hidden = true;
                    self.slots[i].automatic = true;
                    self.slots[i].rank = self.homes;
                    self.homes += 1;
                } else {
                    if src.automatic {
                        self.slots[i].hidden = false;
                        self.slots[i].automatic = false;
                    }
                    self.remove_rank(i);
                }
            }
            Edit::Move { to, home } if to != i => {
                let Some(dst) = self.entries().get(to).copied() else {
                    return false;
                };
                if home {
                    let (a, b) = (src.rank, dst.rank);
                    if a == OFF
                        || b == OFF
                        || src.key.readout.is_some() != dst.key.readout.is_some()
                    {
                        return false;
                    }
                    for e in &mut self.slots[..self.len] {
                        if a < e.rank && e.rank <= b {
                            e.rank -= 1;
                        } else if b <= e.rank && e.rank < a {
                            e.rank += 1;
                        }
                    }
                    self.slots[i].rank = b;
                } else {
                    if src.hidden
                        || dst.hidden
                        || src.key.readout.is_some()
                        || dst.key.readout.is_some()
                    {
                        return false;
                    }
                    if i < to {
                        self.slots[i..=to].rotate_left(1);
                    } else {
                        self.slots[to..=i].rotate_right(1);
                    }
                }
            }
            _ => return false,
        }
        true
    }
    pub fn copy_from(&mut self, src: &Self) {
        self.slots[..src.len].copy_from_slice(src.entries());
        self.len = src.len;
        self.homes = src.homes;
    }
    pub fn encode<'a>(&self, out: &'a mut [u8; MAX_BYTES]) -> &'a [u8] {
        let bytes = &mut out[..PREFIX + SLOT * self.len];
        bytes[..4].copy_from_slice(b"CCL2");
        bytes[4..8].copy_from_slice(&(self.len as u32).to_le_bytes());
        for (b, e) in bytes[PREFIX..].chunks_exact_mut(SLOT).zip(self.entries()) {
            b[..32].copy_from_slice(&e.key.id);
            b[32..36].copy_from_slice(&e.key.readout.unwrap_or(0).to_le_bytes());
            b[36] = e.key.readout.is_some() as u8;
            b[37] = e.hidden as u8;
            b[38] = e.rank;
            b[39] = e.automatic as u8;
        }
        let crc = checksum(&bytes[PREFIX..]);
        bytes[8..12].copy_from_slice(&crc.to_le_bytes());
        bytes
    }
    /// Decode into a scratch order. Publish only on success.
    pub fn decode(&mut self, bytes: &[u8]) -> bool {
        self.len = 0;
        self.homes = 0;
        if !(PREFIX..=MAX_BYTES).contains(&bytes.len()) {
            return false;
        }
        let legacy = match &bytes[..4] {
            b"CCL1" => true,
            b"CCL2" => false,
            _ => return false,
        };
        let n = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        if n > CAPACITY
            || PREFIX + SLOT * n != bytes.len()
            || bytes[8..12] != checksum(&bytes[PREFIX..]).to_le_bytes()
        {
            return false;
        }
        let mut ranks = [false; CAPACITY];
        for b in bytes[PREFIX..].chunks_exact(SLOT) {
            let Some(end) = b[..32].iter().position(|x| *x == 0) else {
                return false;
            };
            let value = u32::from_le_bytes(b[32..36].try_into().unwrap());
            if b[end..32].iter().any(|x| *x != 0)
                || b[36] > 1
                || b[37] > 1
                || b[39] > 1
                || (b[39] != 0 && (legacy || b[36] != 0 || b[37] == 0 || b[38] == OFF))
                || (b[36] == 0 && value != 0)
                || (b[36] == 1 && (b[37] != 0 || b[38] == OFF))
            {
                return false;
            }
            let Some(key) = Key::new(&b[..=end], (b[36] != 0).then_some(value)) else {
                return false;
            };
            if self.find(key).is_some() {
                return false;
            }
            if b[38] != OFF {
                let r = b[38] as usize;
                if r >= n || ranks[r] {
                    return false;
                }
                ranks[r] = true;
                self.homes += 1;
            }
            // CCL1 exposed every newly pinned tool twice. Hide those duplicates
            // on upgrade, preserving manual hides and both relative orders.
            let automatic = b[39] == 1 || (legacy && b[36] == 0 && b[38] != OFF && b[37] == 0);
            self.slots[self.len] = Entry {
                key,
                hidden: automatic || b[37] != 0,
                automatic,
                rank: b[38],
            };
            self.len += 1;
        }
        ranks[..self.homes as usize].iter().all(|v| *v)
    }
}
fn checksum(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}
