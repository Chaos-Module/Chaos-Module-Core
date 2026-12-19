// SPDX-License-Identifier: Apache-2.0
//! One release can run, one can be waiting. Advance the version floor only
//! after UI activation. Deletion retains that floor and the settings directory.
use super::signature::Identity;
use sha2::{Digest, Sha256};

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
#[repr(u8)]
pub enum Bank {
    Empty,
    Legacy,
    A,
    B,
}

impl Bank {
    fn parse(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::Empty,
            1 => Self::Legacy,
            2 => Self::A,
            3 => Self::B,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub live: Bank,
    pub floor: Identity,
    pub waiting: Bank,
    pub next: Identity,
    pub trying: bool,
}

const NONE: Identity = Identity {
    code: 0,
    hash: [0; 32],
};
pub const BYTES: usize = 112;

impl State {
    pub fn new(legacy: bool, floor: Identity) -> Self {
        Self {
            live: if legacy && floor.code != 0 {
                Bank::Legacy
            } else {
                Bank::Empty
            },
            floor,
            waiting: Bank::Empty,
            next: NONE,
            trying: false,
        }
    }

    pub fn offer(&self, candidate: Identity) -> Option<(Self, Bank)> {
        if self.trying || candidate.code == 0 {
            return None;
        }
        let previous = if self.waiting == Bank::Empty {
            self.floor
        } else {
            self.next
        };
        if candidate.code < previous.code
            || (candidate.code == previous.code && candidate != previous)
        {
            return None;
        }
        if self.live != Bank::Empty && candidate == self.floor {
            return Some((*self, self.live));
        }
        let waiting = if self.live == Bank::A {
            Bank::B
        } else {
            Bank::A
        };
        Some((
            Self {
                waiting,
                next: candidate,
                ..*self
            },
            waiting,
        ))
    }

    pub fn begin(self) -> Option<Self> {
        (self.waiting != Bank::Empty && !self.trying).then_some(Self {
            trying: true,
            ..self
        })
    }

    pub fn rollback(self) -> Self {
        Self {
            waiting: Bank::Empty,
            next: NONE,
            trying: false,
            ..self
        }
    }

    pub fn confirm(self) -> Option<Self> {
        self.trying.then_some(Self {
            live: self.waiting,
            floor: self.next,
            ..self.rollback()
        })
    }

    pub fn removed(self) -> Self {
        Self::new(false, self.floor)
    }

    // The checksum detects a torn/corrupt record. It is never authority to
    // execute an archive. The selected release must verify at each cold boot.
    pub fn encode(self) -> [u8; BYTES] {
        let mut b = [0; BYTES];
        b[..4].copy_from_slice(b"CUJ1");
        b[4] = self.live as u8;
        b[5] = self.waiting as u8;
        b[6] = self.trying as u8;
        for (at, id) in [(8, self.floor), (44, self.next)] {
            b[at..at + 4].copy_from_slice(&id.code.to_le_bytes());
            b[at + 4..at + 36].copy_from_slice(&id.hash);
        }
        let digest = Sha256::digest(&b[..80]);
        b[80..].copy_from_slice(&digest);
        b
    }

    pub fn decode(b: &[u8; BYTES], baseline: Identity) -> Option<Self> {
        if !b.starts_with(b"CUJ1")
            || b[6] > 1
            || b[7] != 0
            || Sha256::digest(&b[..80])[..] != b[80..]
        {
            return None;
        }
        let id = |at: usize| Identity {
            code: u32::from_le_bytes(b[at..at + 4].try_into().unwrap()),
            hash: b[at + 4..at + 36].try_into().unwrap(),
        };
        let state = Self {
            live: Bank::parse(b[4])?,
            waiting: Bank::parse(b[5])?,
            trying: b[6] != 0,
            floor: id(8),
            next: id(44),
        };
        if state.floor.code < baseline.code
            || (state.floor.code == baseline.code && state.floor != baseline)
            || (state.live == Bank::Legacy && (baseline.code == 0 || state.floor != baseline))
            || (matches!(state.live, Bank::A | Bank::B) && state.floor == baseline)
        {
            return None;
        }
        if state.waiting == Bank::Empty {
            return (state.next == NONE && !state.trying).then_some(state);
        }
        let (expected, _) = state.rollback().offer(state.next)?;
        (state.next.code > baseline.code
            && state.waiting == expected.waiting
            && state.next == expected.next)
            .then_some(state)
    }
}
