#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub(crate) enum Error {
    Bad = 1,
    NotFound = 2,
    Access = 3,
    Exists = 4,
    Busy = 8,
    Io = 9,
    Crc = 10,
    Sequence = 11,
    Unsupported = 12,
    TooLarge = 13,
}
