//! Shared filesystem names and bounded view model, independent of firmware/UI.
pub const MAX_FOLDER:usize=63;
pub const ROOT:&[u8]=b"/data/chaos/plugin\0";
pub const LIMIT:usize=64;
pub const NO_APPROVAL:usize=usize::MAX;

#[derive(Clone,Copy,PartialEq,Eq)]
pub enum State { Ready, Active, Unapproved, Invalid, RestartRequired, Failed, Duplicate }
#[derive(Clone,Copy)]
pub struct Entry {
    pub id:[u8;MAX_FOLDER+1],
    pub approved:usize,
    pub state:State,
    pub version:&'static [u8],
    pub title:&'static [u8],
    pub author:&'static [u8],
}
impl Entry {
    pub const EMPTY:Self=Self {id:[0;MAX_FOLDER+1],approved:NO_APPROVAL,state:State::Unapproved,version:"版本未知\0".as_bytes(),title:b"\0",author:"未提供\0".as_bytes()};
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
pub fn valid_folder(id:&[u8])->bool {
    !id.is_empty() && id.len()<=MAX_FOLDER && id[0].is_ascii_alphanumeric() &&
        id.iter().all(|b|b.is_ascii_alphanumeric() || *b==b'_' || *b==b'-')
}
pub struct Path {bytes:[u8;128],len:usize}
impl Path {
    pub fn new(id:&[u8],package:bool)->Option<Self> {
        if !valid_folder(id) {return None;}
        Self::with_suffix(id,if package {b"/module.chaos-module"}else{b"/module.elf"})
    }
    pub fn with_suffix(id:&[u8],suffix:&[u8])->Option<Self> {
        if !valid_folder(id) || suffix.len()>27 {return None;}
        let mut result=Self {bytes:[0;128],len:0};
        for part in [b"/data/chaos/plugin/".as_slice(),id,
            suffix] {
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
        assert!(Path::new(b"example-module",false).is_some());
        assert!(Path::new(&[b'A';MAX_FOLDER],true).is_some());
        assert!(Path::new(&[b'a';MAX_FOLDER+1],false).is_none());
        for id in [b"".as_slice(),b"..",b"a/b",b"a\\b",b"a\0b",b"-bad",b"a.b"] {
            assert!(Path::new(id,false).is_none());
        }
    }
}
