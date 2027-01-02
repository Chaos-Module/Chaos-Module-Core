// Owner-scoped home contributions copied from module activation. Core knows
// neither business titles nor metric formatting; all widgets use chaos-ui.
use crate::{cube_abi::Resident,cube_runtime,io};
use chaos_sdk::cube::{HomeCard,HomeCardValue,SampleResources,MAX_HOME_CARDS};
use core::{ffi::c_void,mem,ptr};

pub(crate) const LIMIT:usize=32;
#[derive(Clone,Copy)]
struct Card {owner:usize,spec:HomeCard,view:Option<chaos_ui::CardReadout>}
struct Activation {owner:u32,resident:Resident,sampler:Option<SampleResources>,
    cards:[Option<HomeCard>;MAX_HOME_CARDS],count:usize}
// UI owner only. No borrowed registry storage survives a module callback.
static mut ACTIVATING:Option<Activation>=None;
static mut CARDS:[Option<Card>;LIMIT]=[None;LIMIT];
static mut READING:bool=false;

pub(crate) unsafe fn activate(index:usize,owner:u32,resident:Resident,invoke:impl FnOnce()->i32)->i32 {
    if !resident.resource_sampler {return invoke();}
    ptr::addr_of_mut!(ACTIVATING).write(Some(Activation {owner,resident,sampler:None,cards:[None;MAX_HOME_CARDS],count:0}));
    let status=invoke();
    let Some(candidate)=ptr::addr_of_mut!(ACTIVATING).replace(None) else{return -22;};
    if status!=0 {return status;}
    if candidate.count==0 && candidate.sampler.is_none() {return -22;}
    let slots=&mut *ptr::addr_of_mut!(CARDS);
    if slots.iter().filter(|slot|slot.is_none()).count()<candidate.count {return -28;}
    for spec in candidate.cards.into_iter().flatten() {
        let slot=slots.iter_mut().find(|slot|slot.is_none()).unwrap();
        *slot=Some(Card {owner:index,spec,view:None});
    }
    crate::homepage::changed();
    0
}

// Legacy sampling registration remains ABI-compatible but does not create
// reserved business cards. New modules explicitly register home contributions.
pub(crate) extern "C" fn register(owner:u32,sampler:Option<SampleResources>)->i32 {
    if !cube_runtime::is_ui_owner() {return -13;}
    let Some(sampler)=sampler else{return -22;};
    let Some(active)=(unsafe {(&mut *ptr::addr_of_mut!(ACTIVATING)).as_mut()}) else{return -13;};
    if active.owner!=owner || !active.resident.contains_callback(sampler as usize) {return -22;}
    if active.sampler.is_some() {return -17;}
    active.sampler=Some(sampler);0
}

pub(crate) unsafe extern "C" fn register_cards(owner:u32,cards:*const HomeCard,count:u32)->i32 {
    if !cube_runtime::is_ui_owner() {return -13;}
    let Some(active)=(&mut *ptr::addr_of_mut!(ACTIVATING)).as_mut() else{return -13;};
    if owner!=active.owner || cards.is_null() || !cards.is_aligned() || count==0
        || count as usize>MAX_HOME_CARDS || !active.resident.contains_data(cards as usize,count as usize*mem::size_of::<HomeCard>()) {return -22;}
    if active.count!=0 {return -17;}
    let source=core::slice::from_raw_parts(cards,count as usize);
    for (index,card) in source.iter().enumerate() {
        if card.size!=mem::size_of::<HomeCard>() as u32 || card.progress>1
            || !card.refresh.is_some_and(|callback|active.resident.contains_callback(callback as usize))
            || !valid_text(&card.title) || card.title[0]==0
            || source[..index].iter().any(|other|other.key==card.key) {return -22;}
    }
    for (slot,spec) in active.cards.iter_mut().zip(source) {*slot=Some(*spec);}
    active.count=count as usize;0
}
fn valid_text(text:&[u8])->bool {
    let Some(end)=text.iter().position(|byte|*byte==0) else{return false;};
    core::str::from_utf8(&text[..end]).is_ok() && !text[..end].iter().any(u8::is_ascii_control)
}

pub(crate) unsafe fn remove(index:usize) {
    for slot in &mut *ptr::addr_of_mut!(CARDS) {
        if slot.is_some_and(|card|card.owner==index) {*slot=None;}
    }
    crate::homepage::changed();
}
pub(crate) unsafe fn unmount() {
    for card in (&mut *ptr::addr_of_mut!(CARDS)).iter_mut().flatten() {card.view=None;}
}
/// The activation owns this slot. Never keep a pointer to the registry while
/// invoking a component or a module callback.
pub(crate) unsafe fn registered(slot:usize)->Option<(usize,HomeCard)> {
    let card=(&*ptr::addr_of!(CARDS)).get(slot).copied().flatten()?;
    Some((card.owner,card.spec))
}
pub(crate) unsafe fn mount_one(slot:usize,parent:*mut c_void,y:i32)->Option<i32> {
    let (owner,spec)=registered(slot)?;
    let progress=spec.progress==1;
    #[cfg(chaos_n67)]
    let overlay=n67_readout::backend();
    #[cfg(not(chaos_n67))]
    let overlay=crate::ui::overlay_backend();
    let view=chaos_ui::home_readout_card(&crate::components::backend(),&overlay,
        parent,y,&spec.title,progress);
    let card=(&mut *ptr::addr_of_mut!(CARDS))[slot].as_mut()?;
    if card.owner!=owner || card.spec.key!=spec.key {return None;}
    card.view=Some(view);
    Some(chaos_ui::home_readout_height(progress))
}
#[cfg(not(chaos_target_generated))]
pub(crate) unsafe fn mount(parent:*mut c_void, top:i32)->i32 {
    let mut y=top+12;
    for index in 0..LIMIT {
        if let Some(h)=mount_one(index,parent,y) {y+=h+12;}
    }
    if y==top+12 {top+6}else{y+3}
}
pub(crate) unsafe fn refresh() {
    #[cfg(chaos_n67)]
    let b=n67_readout::samples();
    #[cfg(not(chaos_n67))]
    let b=crate::ui::overlay_backend();
    for index in 0..LIMIT {
        let Some(card)=(*ptr::addr_of!(CARDS))[index] else{continue;};
        let (Some(view),Some(callback))=(card.view,card.spec.refresh) else{continue;};
        let mut value=HomeCardValue::EMPTY;
        READING=true;
        let status=callback(card.spec.key,read_source,&mut value);
        READING=false;
        let valid=status==0 && valid_text(&value.text) && (-1..=100).contains(&value.percent);
        chaos_ui::update_readout(&b,view,if valid {&value.text}else{b"--\0"},
            if valid && value.percent>=0 {Some(value.percent as u32)}else{None});
    }
}

// The N67 compositor loses LV_PART_INDICATOR when it snapshots a page.
// Keep both pieces in the card's native object tree. The firmware still
// owns the entire app transition; no page animation is started here.
#[cfg(chaos_n67)]
mod n67_readout {
    use core::ffi::c_void;
    use chaos_ui::{CardSpec, OverlayBackend, FLAG_CLICKABLE, FLAG_HIDDEN, THEME};
    use chaos_ui::motion::{ONE, Preset};

    const WIDTH: i32 = THEME.card_w - 40;
    const HEIGHT: i32 = 13;

    pub(super) fn backend() -> OverlayBackend {
        OverlayBackend { progress_create: create, progress_set: initial, ..crate::ui::overlay_backend() }
    }

    pub(super) fn samples() -> OverlayBackend {
        OverlayBackend { progress_set: sample, ..backend() }
    }

    unsafe extern "C" fn create(parent: *mut c_void, x: i32, y: i32, w: i32, h: i32) -> *mut c_void {
        if (w, h) != (WIDTH, HEIGHT) { return core::ptr::null_mut(); }
        let b = crate::components::backend();
        let track = chaos_ui::card_with_background(&b, parent, CardSpec { x, y, w, h }, THEME.surface_alt);
        if track.is_null() { return track; }
        (b.object_clear_flag)(track, FLAG_CLICKABLE);
        (b.object_set_radius)(track, h / 2);
        let fill = chaos_ui::card_with_background(&b, track, CardSpec { x: 0, y: 0, w: 1, h }, 0xd9d9d9);
        if !fill.is_null() {
            (b.object_clear_flag)(fill, FLAG_CLICKABLE);
            (b.object_set_radius)(fill, h / 2);
            (b.object_add_flag)(fill, FLAG_HIDDEN);
        }
        fill
    }

    // The shared card constructor seeds zero before any readings exist.
    // Don't attach that placeholder to the animation track.
    unsafe extern "C" fn initial(fill: *mut c_void, percent: u32) {
        draw(fill, percent.min(100) as i32 * ONE);
    }

    unsafe extern "C" fn sample(fill: *mut c_void, percent: u32) {
        let target = percent.min(100) as i32 * ONE;
        // First sample is exact; only later changes interpolate.
        crate::motion::value_to(fill, target, target, Preset::Layout, draw);
    }

    unsafe fn draw(fill: *mut c_void, value: i32) {
        if fill.is_null() { return; }
        let b = crate::components::backend();
        let percent = ((value + ONE / 2) / ONE).clamp(0, 100);
        if percent == 0 {
            (b.object_add_flag)(fill, FLAG_HIDDEN);
        } else {
            (b.object_set_size)(fill, WIDTH * percent / 100, HEIGHT);
            (b.object_clear_flag)(fill, FLAG_HIDDEN);
        }
    }
}
unsafe extern "C" fn read_source(field:u32,output:*mut u8,capacity:u32)->i32 {
    if !cube_runtime::is_ui_owner() || !*ptr::addr_of!(READING) {return -13;}
    if output.is_null() || !(1..=1024).contains(&capacity) {return -22;}
    let path:&[u8]=match field {
        chaos_sdk::cube::CPU_USAGE=>b"/proc/cpuload\0",
        chaos_sdk::cube::USER_MEMORY=>b"/proc/meminfo\0",
        #[cfg(chaos_p65)]
        chaos_sdk::cube::DATA_STORAGE=>return crate::platform::read_data_usage(output, capacity),
        #[cfg(not(chaos_p65))]
        chaos_sdk::cube::DATA_STORAGE=>b"/proc/fs/usage\0",
        _=>return -22,
    };
    io::chaos_fs_read(path.as_ptr(),output,capacity)
}
