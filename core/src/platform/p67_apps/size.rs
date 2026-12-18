// SPDX-License-Identifier: Apache-2.0
//! Incremental, read-only size scan. No app-supplied paths. Open every
//! directory component with O_NOFOLLOW, never descend through a link, and
//! drop all owned descriptors when the detail route leaves the screen.
use super::{
    catalog::{name, package_id, Package},
    Result,
};
use crate::platform::{self, p67_storage::File};
use chaos_sdk::valid_directory_component;
const ROOTS: [&[u8]; 13] = [
    b"app",
    b"quickapp/system",
    b"cache",
    b"files",
    b"mass",
    b"tmp",
    b"quickapp/app",
    b"app/quickapp",
    b"quickapp",
    b"quickapp/cache",
    b"quickapp/files",
    b"quickapp/mass",
    b"app/system",
];
const DIR: i32 = 0xc01;
const DEPTH: usize = 8;
const MAX_ENTRIES: u32 = 8192;
pub(super) struct Scan {
    pub package: Package,
    pub revision: [u8; 32],
    next: usize,
    path: [u8; 256],
    length: usize,
    stack: [Option<(File, usize)>; DEPTH],
    depth: usize,
    bytes: u32,
    entries: u32,
    pub result: Option<Result<u32>>,
}
impl Scan {
    pub fn new(package: Package, revision: [u8; 32]) -> Self {
        Self {
            package,
            revision,
            next: 0,
            path: [0; 256],
            length: 0,
            stack: [const { None }; DEPTH],
            depth: 0,
            bytes: 0,
            entries: 0,
            result: None,
        }
    }
    fn push(&mut self, part: &[u8]) -> Result<()> {
        let end = self.length + 1 + part.len();
        if end >= self.path.len() || !valid_directory_component(part) {
            return Err(-75);
        }
        self.path[self.length] = b'/';
        self.path[self.length + 1..end].copy_from_slice(part);
        self.length = end;
        self.path[end] = 0;
        Ok(())
    }
    fn enter(&mut self) -> Result<()> {
        if self.depth >= DEPTH {
            return Err(-75);
        }
        let file = File::open(&self.path[..=self.length], DIR)?;
        self.stack[self.depth] = Some((file, self.length));
        self.depth += 1;
        Ok(())
    }
    fn root(&mut self) -> Result<()> {
        let pkg = self.package;
        if !package_id(name(&pkg)) {
            return Err(-22);
        }
        let prefix = ROOTS[self.next];
        self.next += 1;
        self.length = 0;
        self.push(b"data")?;
        for part in prefix.split(|b| *b == b'/') {
            self.push(part)?;
            drop(File::open(&self.path[..=self.length], DIR)?);
        }
        self.push(name(&pkg))?;
        self.enter()
    }
    fn step(&mut self) -> Result<bool> {
        if self.depth == 0 {
            if self.next == ROOTS.len() {
                return Ok(true);
            }
            match self.root() {
                Err(-2) | Ok(()) => return Ok(false),
                Err(e) => return Err(e),
            }
        }
        let (dir, len) = self.stack[self.depth - 1].as_ref().ok_or(-5)?;
        self.length = *len;
        let mut record = [0u8; 98];
        let n = unsafe { platform::fs_read(dir.0, record.as_mut_ptr().cast(), 98) };
        if n == 0 {
            self.depth -= 1;
            self.stack[self.depth] = None;
            return Ok(false);
        }
        if n != 98 {
            return Err(-5);
        }
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return Err(-75);
        }
        let part = name(&record[1..]);
        if part.len() >= 97 {
            return Err(-5);
        }
        if matches!(part, b"." | b"..") {
            return Ok(false);
        }
        self.push(part)?;
        match record[0] {
            4 => self.enter()?,
            8 => {
                let f = File::open(&self.path[..=self.length], platform::O_RDONLY)?;
                let n = u32::try_from(f.seek(0, 2)?).map_err(|_| -75)?;
                self.bytes = self.bytes.checked_add(n).ok_or(-75)?;
            }
            _ => {} // Unknown or symbolic entry. Never follow it.
        }
        Ok(false)
    }
    pub fn advance(&mut self) -> bool {
        if self.result.is_some() {
            return false;
        }
        let start = unsafe { platform::motion_milliseconds() };
        for step in 0..24 {
            if step > 0 && step % 4 == 0 {
                if let Some(t) = start {
                    if unsafe { platform::motion_milliseconds() }
                        .is_some_and(|now| now.wrapping_sub(t) >= 3)
                    {
                        break;
                    }
                }
            }
            let result = match self.step() {
                Ok(false) => continue,
                Ok(true) => Ok(self.bytes),
                Err(e) => Err(e),
            };
            self.stack.fill_with(|| None);
            self.depth = 0;
            self.result = Some(result);
            return true;
        }
        false
    }
}
