//! Bounded CCN1 frames inside the Android ChaosConnect WearPacket envelope.

pub(super) const CHUNK: usize = 2048;
const HEADER: usize = 16;
pub(super) const MAX_PAYLOAD: usize = CHUNK + 256;
pub(super) const MAX_PACKET: usize = HEADER + MAX_PAYLOAD + 96;
pub(super) const MAX_RECORD: usize = 4 + MAX_PACKET;
const NAME: &[u8] = b"ChaosConnect";
pub(super) const CRC_START: u32 = !0;

pub(super) fn crc_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    crc
}

fn frame_crc(head: &[u8], payload: &[u8]) -> u32 {
    !crc_update(crc_update(CRC_START, head), payload)
}

pub(super) struct Request<'a> {
    pub id: u32,
    pub op: u8,
    pub payload: &'a [u8],
}

impl<'a> Request<'a> {
    pub fn decode(packet: &'a [u8]) -> Option<Self> {
        if packet.len() > MAX_PACKET {
            return None;
        }
        let outer = Fields::new(packet);
        if outer.unique(1)? != Field::Number(0) {
            return None;
        }
        let Field::Number(number) = outer.unique(2)? else {
            return None;
        };
        let id = u32::try_from(number).ok()?;
        let app = Fields::new(outer.bytes(22)?);
        let message = Fields::new(app.bytes(9)?);
        let basic = Fields::new(message.bytes(1)?);
        if basic.bytes(1)? != NAME || !matches!(basic.find(2)?, None | Some(Field::Bytes([]))) {
            return None;
        }
        let frame = message.bytes(2)?;
        let head = frame.get(..HEADER)?;
        let payload = &frame[HEADER..];
        let request_id = u16::from_le_bytes(head[8..10].try_into().ok()?);
        let size = u16::from_le_bytes(head[10..12].try_into().ok()?) as usize;
        let checksum = u32::from_le_bytes(head[12..16].try_into().ok()?);
        if &head[..6] != b"CCN1\x01\x00"
            || head[7] != 0
            || request_id == 0
            || id as u16 != request_id
            || size > MAX_PAYLOAD
            || size != payload.len()
            || checksum != frame_crc(&head[..12], payload)
        {
            return None;
        }
        Some(Self {
            id,
            op: head[6],
            payload,
        })
    }

    pub fn encode_reply(
        &self,
        status: u8,
        payload: &[u8],
        output: &mut [u8; MAX_RECORD],
    ) -> Option<usize> {
        if payload.len() > MAX_PAYLOAD {
            return None;
        }
        let mut header = *b"CCN1\x01\x01\0\0\0\0\0\0\0\0\0\0";
        header[6] = self.op;
        header[7] = status;
        header[8..10].copy_from_slice(&(self.id as u16).to_le_bytes());
        header[10..12].copy_from_slice(&(payload.len() as u16).to_le_bytes());
        let crc = frame_crc(&header[..12], payload);
        header[12..16].copy_from_slice(&crc.to_le_bytes());
        let basic = b"\x0a\x0cChaosConnect\x12\x00";
        let frame = HEADER + payload.len();
        let message = 2 + basic.len() + 1 + number_size(frame) + frame;
        let app = 1 + number_size(message) + message;
        let mut out = Writer {
            rest: &mut output[4..],
            used: 0,
        };
        out.put(&[8, 0, 16])?;
        out.number(self.id as usize)?;
        out.put(&[0xb2, 1])?;
        out.number(app)?;
        out.put(&[0x4a])?;
        out.number(message)?;
        out.put(&[0x0a, basic.len() as u8])?;
        out.put(basic)?;
        out.put(&[0x12])?;
        out.number(frame)?;
        out.put(&header)?;
        out.put(payload)?;
        let used = out.used;
        output[..4].copy_from_slice(&(used as u32).to_le_bytes());
        Some(4 + used)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Fixed,
}

#[derive(Clone, Copy)]
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self(bytes)
    }

    fn unique(self, id: u64) -> Option<Field<'a>> {
        self.find(id)?.filter(|field| *field != Field::Fixed)
    }

    fn bytes(self, id: u64) -> Option<&'a [u8]> {
        match self.unique(id)? {
            Field::Bytes(bytes) => Some(bytes),
            _ => None,
        }
    }

    fn find(mut self, id: u64) -> Option<Option<Field<'a>>> {
        let mut found = None;
        while !self.0.is_empty() {
            let tag = self.number()?;
            let field_id = tag >> 3;
            if field_id == 0 || field_id > 0x1fff_ffff {
                return None;
            }
            let value = match tag & 7 {
                0 => Field::Number(self.number()?),
                1 => {
                    self.take(8)?;
                    Field::Fixed
                }
                2 => {
                    let count = usize::try_from(self.number()?).ok()?;
                    Field::Bytes(self.take(count)?)
                }
                5 => {
                    self.take(4)?;
                    Field::Fixed
                }
                _ => return None,
            };
            if field_id == id && found.replace(value).is_some() {
                return None;
            }
        }
        Some(found)
    }

    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (value, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(value)
    }

    fn number(&mut self) -> Option<u64> {
        for index in 0..10 {
            let byte = *self.0.get(index)?;
            if index == 9 && byte > 1 {
                return None;
            }
            if byte & 0x80 == 0 {
                // A constant-width shift keeps the native ARM module free of
                // the compiler's external variable-width 64-bit helper.
                let bytes = self.take(index + 1)?;
                return Some(bytes.iter().rev().fold(0, |value, byte| {
                    (value << 7) | u64::from(byte & 0x7f)
                }));
            }
        }
        None
    }
}

fn number_size(value: usize) -> usize {
    (usize::BITS - value.leading_zeros()).div_ceil(7).max(1) as usize
}

struct Writer<'a> {
    rest: &'a mut [u8],
    used: usize,
}

impl Writer<'_> {
    fn put(&mut self, bytes: &[u8]) -> Option<()> {
        let end = self.used.checked_add(bytes.len())?;
        self.rest.get_mut(self.used..end)?.copy_from_slice(bytes);
        self.used = end;
        Some(())
    }

    fn number(&mut self, mut number: usize) -> Option<()> {
        while number >= 128 {
            self.put(&[(number as u8 & 0x7f) | 0x80])?;
            number >>= 7;
        }
        self.put(&[number as u8])
    }
}

pub(super) struct Stream {
    record: [u8; MAX_RECORD],
    used: usize,
}

impl Stream {
    pub const fn new() -> Self {
        Self {
            record: [0; MAX_RECORD],
            used: 0,
        }
    }

    pub fn reset(&mut self) {
        self.used = 0;
    }

    pub fn remaining(&self) -> usize {
        if self.used < 4 {
            4 - self.used
        } else {
            let length = u32::from_le_bytes(self.record[..4].try_into().unwrap()) as usize;
            4 + length - self.used
        }
    }

    /// The adapter closes the stream if a record cannot be framed.
    pub fn feed(&mut self, mut bytes: &[u8], mut record: impl FnMut(&[u8])) -> bool {
        while !bytes.is_empty() {
            let limit = self.used + self.remaining();
            let count = bytes.len().min(limit - self.used);
            self.record[self.used..self.used + count].copy_from_slice(&bytes[..count]);
            bytes = &bytes[count..];
            self.used += count;
            if self.used == 4 {
                let length = u32::from_le_bytes(self.record[..4].try_into().unwrap()) as usize;
                if !(1..=MAX_PACKET).contains(&length) {
                    self.reset();
                    return false;
                }
            } else if self.used == limit && limit > 4 {
                record(&self.record[4..limit]);
                self.used = 0;
            }
        }
        true
    }
}
