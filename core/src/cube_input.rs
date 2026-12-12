//! Owner-scoped copied input sessions. The actual keyboard is a Cube provider.
use crate::{cube_abi::Resident,cube_pages,cube_runtime};
use core::{ptr,slice,str};
const LIMIT:usize=512;
#[derive(Clone,Copy)]
struct Provider {index:usize,owner:u32,page:u32}
struct Candidate {index:usize,owner:u32,count:u32,page:Option<u32>}
#[derive(Clone, Copy, PartialEq, Eq)]
enum InputStyle { Text, Numeric, Command, Dialog, Percent }

impl InputStyle {
    fn numeric(self) -> bool { matches!(self, Self::Numeric | Self::Percent) }
}

struct Session {
    caller: u32,
    bytes: [u8; LIMIT],
    length: usize,
    state: u32,
    generation: u32,
    style: InputStyle,
    completion: u32,
}
static mut PROVIDER:Option<Provider>=None;
static mut ACTIVATING:Option<Candidate>=None;
static mut SESSION:Option<Session>=None;
static mut ROUTE:Option<(usize,u32)>=None;
static mut RETURN:bool=false;
static mut GENERATION:u32=0;

pub(crate) unsafe fn activate(index:usize,owner:u32,resident:Resident,invoke:impl FnOnce()->i32)->i32 {
    ACTIVATING=Some(Candidate {index,owner,count:resident.pages.map_or(0,|p|p.count),page:None});
    let status=invoke();
    let candidate=ptr::replace(ptr::addr_of_mut!(ACTIVATING),None).unwrap();
    if status==0 {
        if let Some(page)=candidate.page {PROVIDER=Some(Provider {index:candidate.index,owner,page});}
    }
    status
}
pub(crate) extern "C" fn register(owner:u32,page:u32)->i32 {
    if !cube_runtime::is_ui_owner() {return -13;}
    unsafe {
        let Some(candidate)=(&mut *ptr::addr_of_mut!(ACTIVATING)).as_mut() else{return -13;};
        if candidate.owner!=owner || page>=candidate.count {return -22;}
        if matches!(PROVIDER,Some(_)) || candidate.page.is_some() {return -17;}
        candidate.page=Some(page);0
    }
}
pub(crate) unsafe fn managed_only(index:usize)->bool {
    PROVIDER.is_some_and(|p|p.index==index)
}
pub(crate) unsafe fn remove(index:usize,owner:u32) {
    let provider=PROVIDER.is_some_and(|p|p.index==index);
    if provider {PROVIDER=None;}
    if provider || (&*ptr::addr_of!(SESSION)).as_ref().is_some_and(|s|s.caller==owner) {
        SESSION=None;ROUTE=None;RETURN=true;
    }
}
pub(crate) unsafe extern "C" fn request(owner:u32,initial:*const u8,length:u32)->i32 {
    request_session(owner, initial, length, InputStyle::Text, 0)
}
pub(crate) unsafe extern "C" fn request_numeric(owner:u32,initial:*const u8,length:u32,completion:u32)->i32 {
    if completion>u16::MAX as u32 {return -22;}
    request_session(owner, initial, length, InputStyle::Numeric, completion)
}
pub(crate) unsafe extern "C" fn request_text(owner:u32,initial:*const u8,length:u32,completion:u32)->i32 {
    if completion>u16::MAX as u32 {return -22;}
    let style = if completion == 11 { InputStyle::Command } else { InputStyle::Text };
    request_session(owner, initial, length, style, completion)
}

pub(crate) unsafe extern "C" fn request_styled_input(
    owner: u32, initial: *const u8, length: u32, completion: u32, style: u32,
) -> i32 {
    if completion > u16::MAX as u32 { return -22; }
    let style = match style {
        3 => InputStyle::Dialog,
        4 => InputStyle::Percent,
        _ => return -22,
    };
    request_session(owner, initial, length, style, completion)
}

unsafe fn request_session(owner:u32,initial:*const u8,length:u32,style:InputStyle,completion:u32)->i32 {
    if !cube_runtime::is_ui_owner() || !cube_pages::event_owner(owner) {return -13;}
    let Some(provider)=PROVIDER else{return -19;};
    if matches!(SESSION,Some(_)) || matches!(ROUTE,Some(_)) {return -16;}
    if length as usize>LIMIT || length!=0 && initial.is_null() {return -22;}
    let bytes=if length==0 {&[]}else{slice::from_raw_parts(initial,length as usize)};
    let Ok(text)=str::from_utf8(bytes) else{return -22;};
    if text.chars().any(|c|c=='\0' || c.is_control()) {return -22;}
    if style.numeric() && !bytes.iter().all(u8::is_ascii_digit) {return -22;}
    let Some(generation)=GENERATION.checked_add(1) else{return -75;};
    GENERATION=generation;
    let mut session=Session {caller:owner,bytes:[0;LIMIT],length:bytes.len(),state:1,generation,style,completion};
    session.bytes[..bytes.len()].copy_from_slice(bytes);
    SESSION=Some(session);ROUTE=Some((provider.index,provider.page));0
}
pub(crate) unsafe extern "C" fn read(owner:u32,output:*mut u8,capacity:u32,state:*mut u32)->i32 {
    if !cube_runtime::is_ui_owner() || !cube_pages::callback_owner(owner) {return -13;}
    let Some(session)=(&mut *ptr::addr_of_mut!(SESSION)).as_mut() else{return -2;};
    let provider=PROVIDER.is_some_and(|p|p.owner==owner) && session.state==1;
    if !provider && owner!=session.caller {return -13;}
    if output.is_null() || state.is_null() || !state.is_aligned() || capacity<=session.length as u32 {return -28;}
    ptr::copy_nonoverlapping(session.bytes.as_ptr(),output,session.length);output.add(session.length).write(0);
    state.write(session.state);
    let length=session.length as i32;
    if owner==session.caller && session.state!=1 {SESSION=None;}
    length
}
pub(crate) unsafe extern "C" fn edit(owner:u32,scalar:u32)->i32 {
    if !provider_event(owner) {return -13;}
    let Some(session)=(&mut *ptr::addr_of_mut!(SESSION)).as_mut() else{return -2;};
    if session.state!=1 {return -22;}
    if scalar==0x110000 {
        if session.length>0 {
            session.length-=1;
            while session.length>0 && session.bytes[session.length]&0xc0==0x80 {session.length-=1;}
            session.bytes[session.length..].fill(0);
        }
    } else {
        if session.style.numeric() && !(b'0' as u32..=b'9' as u32).contains(&scalar) {return -22;}
        let Some(ch)=char::from_u32(scalar).filter(|c|!c.is_control()) else{return -22;};
        let mut encoded=[0;4];let bytes=ch.encode_utf8(&mut encoded).as_bytes();
        if session.length+bytes.len()>LIMIT {return -28;}
        session.bytes[session.length..session.length+bytes.len()].copy_from_slice(bytes);
        session.length+=bytes.len();
    }
    0
}
pub(crate) unsafe extern "C" fn finish(owner:u32,accept:u32)->i32 {
    if !provider_event(owner) {return -13;}
    if accept>1 {return -22;}
    let Some(session)=(&mut *ptr::addr_of_mut!(SESSION)).as_mut() else{return -2;};
    if session.state!=1 {return -22;}
    session.state=if accept==1 {2}else{3};
    if accept==0 {session.bytes.fill(0);session.length=0;}
    RETURN=true;0
}
unsafe fn provider_event(owner:u32)->bool {
    cube_runtime::is_ui_owner() && cube_pages::event_owner(owner) && PROVIDER.is_some_and(|p|p.owner==owner)
}
pub(crate) unsafe fn take_route()->Option<(usize,u32)> {ptr::replace(ptr::addr_of_mut!(ROUTE),None)}
pub(crate) unsafe fn take_return()->bool {ptr::replace(ptr::addr_of_mut!(RETURN),false)}
/// Opt-in result notification, dispatched after restoring the caller route.
pub(crate) unsafe fn take_completion()->Option<(u32,u32)> {
    let session=(&mut *ptr::addr_of_mut!(SESSION)).as_mut()?;
    if session.state==1 || session.completion==0 {return None;}
    Some((session.caller,core::mem::take(&mut session.completion)))
}
pub(crate) unsafe extern "C" fn kind(owner: u32) -> u32 {
    if generation(owner) == 0 { return u32::MAX; }
    match (&*ptr::addr_of!(SESSION)).as_ref().map(|session| session.style) {
        Some(InputStyle::Text) => 0,
        Some(InputStyle::Numeric | InputStyle::Percent) => 1,
        Some(InputStyle::Command) => 2,
        Some(InputStyle::Dialog) => 3,
        None => u32::MAX,
    }
}

pub(crate) unsafe fn editor() -> chaos_ui::KeyboardEditor {
    use chaos_ui::KeyboardEditor;
    match (&*ptr::addr_of!(SESSION)).as_ref().map(|session| session.style) {
        Some(InputStyle::Numeric) => KeyboardEditor::Numeric { percent: false },
        Some(InputStyle::Percent) => KeyboardEditor::Numeric { percent: true },
        Some(InputStyle::Dialog) => KeyboardEditor::Dialog,
        _ => KeyboardEditor::Mixed,
    }
}

pub(crate) unsafe fn provider_demo() -> bool {
    PROVIDER.zip((&*ptr::addr_of!(SESSION)).as_ref())
        .is_some_and(|(provider, session)| provider.owner == session.caller)
}

/// Header back or a destroyed native activity cancels, without module callbacks.
pub(crate) unsafe fn cancel() {
    if let Some(session)=(&mut *ptr::addr_of_mut!(SESSION)).as_mut() {
        session.bytes.fill(0);session.length=0;session.state=3;
    }
    ROUTE=None;RETURN=true;
}
pub(crate) unsafe fn abandon() {SESSION=None;ROUTE=None;RETURN=false;}

pub(crate) unsafe extern "C" fn generation(owner:u32)->u32 {
    if !cube_runtime::is_ui_owner() || !cube_pages::callback_owner(owner) {return 0;}
    let Some(session)=(&*ptr::addr_of!(SESSION)).as_ref() else{return 0;};
    if session.caller==owner || PROVIDER.is_some_and(|p|p.owner==owner) && session.state==1 {session.generation}else{0}
}
