//! Shared filesystem names and bounded view model, independent of firmware/UI.
use chaos_sdk::MAX_ID;
pub const ROOT:&[u8]=b"/data/chaos/plugin\0";
pub const LIMIT:usize=64;
pub const NO_APPROVAL:usize=usize::MAX;

#[derive(Clone,Copy,PartialEq,Eq)]
pub enum State { Ready, Active, Unapproved, Invalid, RestartRequired, Failed }
#[derive(Clone,Copy)]
pub struct Entry {
    pub id:[u8;MAX_ID+1],
    pub approved:usize,
    pub state:State,
    pub version:&'static [u8],
}
impl Entry {
    pub const EMPTY:Self=Self {id:[0;MAX_ID+1],approved:NO_APPROVAL,state:State::Unapproved,version:b"\0"};
}
#[derive(Clone,Copy)]
pub struct Snapshot {
    pub entries:[Entry;LIMIT],
    pub len:usize,
    pub error:bool,
    pub truncated:bool,
}
impl Snapshot {
    pub const EMPTY:Self=Self {entries:[Entry::EMPTY;LIMIT],len:0,error:false,truncated:false};
}
pub fn valid_id(id:&[u8])->bool {
    !id.is_empty() && id.len()<=MAX_ID && id[0].is_ascii_lowercase() &&
        id.iter().all(|b|b.is_ascii_lowercase() || b.is_ascii_digit() || *b==b'_')
}
pub struct Path {bytes:[u8;128],len:usize}
impl Path {
    pub fn new(id:&[u8],package:bool)->Option<Self> {
        if !valid_id(id) {return None;}
        let mut result=Self {bytes:[0;128],len:0};
        for part in [b"/data/chaos/plugin/".as_slice(),id,
            if package {b"/module.chaos-module".as_slice()}else{b"/module.elf".as_slice()}] {
            result.bytes[result.len..result.len+part.len()].copy_from_slice(part);
            result.len+=part.len();
        }
        result.len+=1;
        Some(result)
    }
    pub fn as_bytes(&self)->&[u8] {&self.bytes[..self.len]}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_paths_reject_escaping_and_reserve_a_terminator() {
        assert_eq!(Path::new(b"example_module",false).unwrap().as_bytes(),b"/data/chaos/plugin/example_module/module.elf\0");
        assert_eq!(Path::new(b"example_module",true).unwrap().as_bytes(),b"/data/chaos/plugin/example_module/module.chaos-module\0");
        for id in [b"".as_slice(),b"..",b"a/b",b"a\\b",b"a\0b",b"A",b"-bad",b"abcdefghijklmnopqrstuvwxyz123456"] {
            assert!(Path::new(id,false).is_none());
        }
    }
}
