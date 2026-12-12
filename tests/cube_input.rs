//! Exercise production input-session rules with explicit UI/callback scopes.
#![allow(dead_code)]
mod cube_abi {
    pub struct Pages {pub count:u32}
    pub struct Resident {pub pages:Option<Pages>}
}
mod cube_runtime {
    pub fn is_ui_owner()->bool {unsafe {super::UI}}
}
mod cube_pages {
    pub unsafe fn event_owner(owner:u32)->bool {super::EVENT==owner}
    pub unsafe fn callback_owner(owner:u32)->bool {super::EVENT==owner || super::RENDER==owner}
}
#[path="../core/src/cube_input.rs"] mod input;
static mut UI:bool=true;
static mut EVENT:u32=0;
static mut RENDER:u32=0;
#[test]
fn copied_scoped_utf8_session_and_provider_lifecycle() {unsafe {
    use cube_abi::{Resident,Pages};
    input::abandon();
    assert_eq!(input::register(9,1),-13);
    let resident=||Resident {pages:Some(Pages {count:2})};
    assert_eq!(input::activate(3,9,resident(),|| {assert_eq!(input::register(8,1),-22);input::register(9,2)}),-22);
    assert_eq!(input::activate(3,9,resident(),|| {assert_eq!(input::register(9,1),0);-1}),-1);
    assert!(!input::managed_only(3));
    assert_eq!(input::activate(3,9,resident(),||input::register(9,1)),0);
    assert!(input::managed_only(3));
    assert_eq!(input::activate(4,10,resident(),||input::register(10,1)),-17);
    EVENT=7;
    assert_eq!(input::request(6,b"x".as_ptr(),1),-13);
    assert_eq!(input::request(7,b"\xff".as_ptr(),1),-22);
    assert_eq!(input::request(7,b"\0".as_ptr(),1),-22);
    let mut initial=*b"hello";
    assert_eq!(input::request(7,initial.as_ptr(),5),0);initial.fill(b'!');
    assert_eq!(input::take_route(),Some((3,1)));
    assert_eq!(input::request(7,b"".as_ptr(),0),-16);
    let mut output=[0;513];let mut state=0;
    EVENT=0;RENDER=9;
    assert_eq!(input::read(9,output.as_mut_ptr(),513,&mut state),5);
    assert_eq!(&output[..6],b"hello\0");assert_eq!(state,1);
    let generation=input::generation(9);assert!(generation>0);
    assert_eq!(input::generation(8),0);
    assert_eq!(input::edit(9,0x1f600),-13); // render cannot mutate.
    EVENT=9;RENDER=0;
    assert_eq!(input::edit(9,0x1f600),0);
    assert_eq!(input::edit(9,0x110000),0);
    assert_eq!(input::edit(9,0xd800),-22);
    assert_eq!(input::edit(9,0),-22);
    assert_eq!(input::edit(9,0x201c),0);
    assert_eq!(input::finish(9,2),-22);
    assert_eq!(input::finish(9,1),0);assert!(input::take_return());
    EVENT=0;RENDER=8;
    assert_eq!(input::read(8,output.as_mut_ptr(),513,&mut state),-13);
    RENDER=7;
    assert_eq!(input::read(7,output.as_mut_ptr(),8,&mut state),-28);
    assert_eq!(input::read(7,output.as_mut_ptr(),513,&mut state),8);
    assert_eq!(state,2);assert_eq!(&output[..8],"hello“".as_bytes());
    assert_eq!(input::read(7,output.as_mut_ptr(),513,&mut state),-2);
    EVENT=7;assert_eq!(input::request(7,[b'a';512].as_ptr(),512),0);
    EVENT=9;assert!(input::generation(9)>generation);assert_eq!(input::edit(9,b'b' as u32),-28);
    input::cancel();assert!(input::take_return());RENDER=7;EVENT=0;
    assert_eq!(input::read(7,output.as_mut_ptr(),513,&mut state),0);assert_eq!(state,3);
    EVENT=7;
    assert_eq!(input::request_numeric(7,b"12a".as_ptr(),3,5),-22);
    assert_eq!(input::request_numeric(7,b"12".as_ptr(),2,65536),-22);
    assert_eq!(input::request_numeric(7,b"12".as_ptr(),2,5),0);
    input::take_route();EVENT=9;
    assert_eq!(input::kind(9),1);assert_eq!(input::kind(8),u32::MAX);
    for scalar in [b'a' as u32,b'.' as u32,b'-' as u32,0x4e2d] {
        assert_eq!(input::edit(9,scalar),-22);
    }
    assert_eq!(input::edit(9,b'0' as u32),0);
    assert_eq!(input::edit(9,0x110000),0);
    assert_eq!(input::finish(9,1),0);assert!(input::take_return());
    assert_eq!(input::take_completion(),Some((7,5)));assert_eq!(input::take_completion(),None);
    EVENT=7;
    assert_eq!(input::read(7,output.as_mut_ptr(),513,&mut state),2);assert_eq!(&output[..2],b"12");
    assert_eq!(input::request_numeric(7,b"123".as_ptr(),3,5),0);
    input::cancel();assert!(input::take_return());
    assert_eq!(input::take_completion(),Some((7,5)));
    assert_eq!(input::read(7,output.as_mut_ptr(),513,&mut state),0);assert_eq!(state,3);
    // Presentation is opt-in. The percent suffix must not enter the ABI buffer.
    use chaos_ui::KeyboardEditor;
    assert_eq!(input::request_styled_input(7,b"12".as_ptr(),2,5,99),-22);
    assert_eq!(input::request_styled_input(7,b"12%".as_ptr(),3,5,4),-22);
    assert_eq!(input::request_styled_input(7,b"12".as_ptr(),2,5,4),0);
    assert_eq!(input::take_route(),Some((3,1)));
    EVENT=9;
    assert_eq!(input::kind(9),1);
    assert!(matches!(input::editor(),KeyboardEditor::Numeric {percent:true}));
    assert_eq!(input::edit(9,b'%' as u32),-22);
    assert_eq!(input::finish(9,1),0);assert!(input::take_return());
    assert_eq!(input::take_completion(),Some((7,5)));
    EVENT=7;
    assert_eq!(input::read(7,output.as_mut_ptr(),513,&mut state),2);
    assert_eq!(&output[..3],b"12\0");
    assert_eq!(input::request_styled_input(7,b"hi".as_ptr(),2,11,3),0);
    assert_eq!(input::take_route(),Some((3,1)));
    EVENT=9;
    assert_eq!(input::kind(9),3);
    assert!(matches!(input::editor(),KeyboardEditor::Dialog));
    assert!(!input::provider_demo());
    input::cancel();assert!(input::take_return());
    assert_eq!(input::take_completion(),Some((7,11)));
    EVENT=7;
    assert_eq!(input::read(7,output.as_mut_ptr(),513,&mut state),0);assert_eq!(state,3);
    assert_eq!(input::request(7,b"private".as_ptr(),7),0);
    input::remove(3,9);assert!(!input::managed_only(3));assert!(input::take_return());
    assert_eq!(input::read(7,output.as_mut_ptr(),513,&mut state),-2);
    assert_eq!(input::request(7,b"".as_ptr(),0),-19);
    UI=false;assert_eq!(input::register(9,1),-13);
}}
