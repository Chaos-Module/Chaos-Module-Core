//! Run Cube lifecycle callbacks on the native UI owner.

use crate::{
    cube_abi::{calling_task, Resident},
    cube_intake::COUNT,
    cube_pages,
    cube_readouts,
    platform,
};
use chaos_sdk::cube::{RegisterResourceSampler,RegisterHomeCards};
use core::{
    cell::UnsafeCell,
    ffi::c_void,
    mem, ptr,
    sync::atomic::{AtomicU32, AtomicU8, AtomicUsize, Ordering},
};

const UI_POLL_MS: u32 = 150;
const IDLE: u8 = 0;
const QUEUED: u8 = 1;
const RUNNING: u8 = 2;
const FINISHED: u8 = 3;

#[repr(C)]
struct HostV1 {
    size: u32,
    abi: u32,
    owner: u32,
    open_page: extern "C" fn(u32, u32) -> i32,
    redraw: extern "C" fn(u32),
    register_resource_sampler: Option<RegisterResourceSampler>,
    register_home_cards:Option<RegisterHomeCards>,
    // Chaos tail after the resource sampler: system switches that a module
    // renders but Core owns. Callbacks report unavailable on targets without a
    // verified firmware path instead of borrowing another target's address.
    get_touch_palm: extern "C" fn(u32) -> i32,
    set_touch_palm: extern "C" fn(u32, u32) -> i32,
    get_brightness: extern "C" fn(u32) -> i32,
    set_brightness: extern "C" fn(u32, u32) -> i32,
    get_auto_brightness: extern "C" fn(u32) -> i32,
    set_auto_brightness: extern "C" fn(u32, u32) -> i32,
    get_screen_timeout_ms: extern "C" fn(u32) -> i32,
    register_input_provider:extern "C" fn(u32,u32)->i32,
    request_input:unsafe extern "C" fn(u32,*const u8,u32)->i32,
    read_input:unsafe extern "C" fn(u32,*mut u8,u32,*mut u32)->i32,
    edit_input:unsafe extern "C" fn(u32,u32)->i32,
    finish_input:unsafe extern "C" fn(u32,u32)->i32,
    input_session:unsafe extern "C" fn(u32)->u32,
    request_numeric:unsafe extern "C" fn(u32,*const u8,u32,u32)->i32,
    input_kind:unsafe extern "C" fn(u32)->u32,
    set_screen_timeout_ms:extern "C" fn(u32,u32)->i32,
    get_datetime:unsafe extern "C" fn(u32,*mut platform::calendar::DateTime)->i32,
    set_date:extern "C" fn(u32,u32,u32)->i32,
    set_time:extern "C" fn(u32,u32,u32)->i32,
    get_screen_flip:extern "C" fn(u32)->i32,
    set_screen_flip:extern "C" fn(u32,u32)->i32,
}

#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(mem::offset_of!(HostV1, register_resource_sampler) == 20);
    assert!(mem::offset_of!(HostV1,register_home_cards)==24);
    assert!(mem::offset_of!(HostV1,get_touch_palm)==28);
    assert!(mem::offset_of!(HostV1, get_brightness) == 36);
    assert!(mem::offset_of!(HostV1, get_screen_timeout_ms) == 52);
    assert!(mem::offset_of!(HostV1,request_numeric)==80);
    assert!(mem::size_of::<HostV1>() == 112);
};

impl HostV1 {
    const fn new(owner: u32, resource_sampler: bool) -> Self {
        Self {
            size: mem::size_of::<Self>() as u32,
            abi: 1,
            owner,
            open_page,
            redraw,
            register_resource_sampler: if resource_sampler { Some(cube_readouts::register) } else { None },
            register_home_cards:if resource_sampler {Some(cube_readouts::register_cards)}else{None},
            get_touch_palm,
            set_touch_palm,
            get_brightness,
            set_brightness,
            get_auto_brightness,
            set_auto_brightness,
            get_screen_timeout_ms,
            register_input_provider:crate::cube_input::register,
            request_input:crate::cube_input::request,
            read_input:crate::cube_input::read,
            edit_input:crate::cube_input::edit,
            finish_input:crate::cube_input::finish,
            input_session:crate::cube_input::generation,
            request_numeric:crate::cube_input::request_numeric,
            input_kind:crate::cube_input::kind,
            set_screen_timeout_ms, get_datetime, set_date, set_time, get_screen_flip, set_screen_flip,
        }
    }
}

extern "C" fn get_touch_palm(_owner: u32) -> i32 {
    if !is_ui_owner() {
        return -13;
    }
    crate::touch_palm::get()
}

extern "C" fn set_touch_palm(_owner: u32, value: u32) -> i32 {
    if !is_ui_owner() {
        return -13;
    }
    crate::touch_palm::set(value)
}

extern "C" fn get_brightness(_owner: u32) -> i32 {
    if !is_ui_owner() { return -13; }
    crate::brightness::get()
}

extern "C" fn get_auto_brightness(_owner: u32) -> i32 {
    if !is_ui_owner() { return -13; }
    crate::brightness::get_auto()
}

extern "C" fn set_brightness(owner: u32, nit: u32) -> i32 {
    if !is_ui_owner() || !unsafe { cube_pages::event_owner(owner) } { return -13; }
    crate::brightness::set(nit)
}

extern "C" fn set_auto_brightness(owner: u32, enabled: u32) -> i32 {
    if !is_ui_owner() || !unsafe { cube_pages::event_owner(owner) } { return -13; }
    crate::brightness::set_auto(enabled)
}

extern "C" fn get_screen_timeout_ms(_owner: u32) -> i32 {
    if !is_ui_owner() { return -13; }
    crate::screen_timeout::get_ms()
}
extern "C" fn set_screen_timeout_ms(owner:u32,milliseconds:u32)->i32 {
    if !is_ui_owner() || !unsafe {cube_pages::event_owner(owner)} {return -13;}
    crate::screen_timeout::set_ms(milliseconds)
}

unsafe extern "C" fn get_datetime(owner:u32,out:*mut platform::calendar::DateTime)->i32 {
    if !is_ui_owner() || !cube_pages::callback_owner(owner) {return -13;}
    if out.is_null() || !out.is_aligned() {return -22;}
    match platform::calendar::now() {Some(value)=>{out.write(value);0},None=>-5}
}
extern "C" fn set_date(owner:u32,month:u32,day:u32)->i32 {
    if !is_ui_owner() || !unsafe {cube_pages::event_owner(owner)} {return -13;}
    platform::calendar::set_date(month,day)
}
extern "C" fn set_time(owner:u32,hour:u32,minute:u32)->i32 {
    if !is_ui_owner() || !unsafe {cube_pages::event_owner(owner)} {return -13;}
    platform::calendar::set_time(hour,minute)
}

static mut ROTATION_OWNER:Option<(u32,u32)>=None;
extern "C" fn get_screen_flip(owner:u32)->i32 {
    if !is_ui_owner() || !unsafe {cube_pages::callback_owner(owner)} {return -13;}
    unsafe {platform::rotation::get()}
}
extern "C" fn set_screen_flip(owner:u32,enabled:u32)->i32 {
    if !is_ui_owner() || !unsafe {cube_pages::event_owner(owner)} {return -13;}
    unsafe {
        if ROTATION_OWNER.is_some_and(|(other,_)|other!=owner) {return -16;}
        let original=platform::rotation::get();if original<0 {return original;}
        let status=platform::rotation::set(enabled);
        if status==0 && ROTATION_OWNER.is_none() {ROTATION_OWNER=Some((owner,original as u32));}
        status
    }
}
unsafe fn release_system(owner:u32) {
    if let Some((other,original))=ROTATION_OWNER {
        if other==owner && platform::rotation::set(original)==0 {ROTATION_OWNER=None;}
    }
}

extern "C" fn open_page(owner: u32, page: u32) -> i32 {
    if !is_ui_owner() {
        return -13;
    }
    unsafe { cube_pages::request_page(owner, page) }
}

extern "C" fn redraw(owner: u32) {
    if is_ui_owner() {
        unsafe {
            cube_pages::request_redraw(owner);
        }
    }
}

static NEXT_OWNER: AtomicU32 = AtomicU32::new(1);
static UI_OWNER: AtomicUsize = AtomicUsize::new(0);
static MAILBOXES: [Mailbox; COUNT] = [const { Mailbox::new() }; COUNT];

// Only dispatch_ui accesses these tables. Each host table has a stable address
// from activation until its module successfully releases callbacks.
static mut HOSTS: [HostV1; COUNT] = [const { HostV1::new(0, false) }; COUNT];
static mut SLOTS: [Slot; COUNT] = [Slot::Disabled; COUNT];

#[derive(Clone, Copy)]
enum Slot {
    Disabled,
    Active(Resident),
    CleanupFailed,
}

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Enable(Resident),
    Disable,
}

#[derive(Clone, Copy)]
pub(crate) enum Outcome {
    Active,
    Disabled,
    ActivationFailed,
    DeactivationFailed,
    RestartRequired,
}

struct Mailbox {
    state: AtomicU8,
    action: UnsafeCell<Action>,
    outcome: UnsafeCell<Outcome>,
}

// The worker writes action only while idle. The UI thread claims it before
// reading it, then publishes outcome. The worker reads outcome before reuse.
unsafe impl Sync for Mailbox {}

impl Mailbox {
    const fn new() -> Self {
        Self {
            state: AtomicU8::new(IDLE),
            action: UnsafeCell::new(Action::Disable),
            outcome: UnsafeCell::new(Outcome::Disabled),
        }
    }
}

pub(crate) unsafe fn start() -> *mut c_void {
    UI_OWNER.store(calling_task(), Ordering::Release);
    platform::lv_timer_create(dispatch_ui, UI_POLL_MS, ptr::null_mut())
}

pub(crate) fn is_ui_owner() -> bool {
    let owner = UI_OWNER.load(Ordering::Acquire);
    owner != 0 && calling_task() == owner
}

/// Only native UI lifecycle callbacks and the Cube UI timer call this.
pub(crate) unsafe fn active(index: usize) -> Option<(Resident, u32)> {
    if index >= COUNT {
        return None;
    }
    let slot = ptr::addr_of!(SLOTS).cast::<Slot>().add(index).read();
    if let Slot::Active(resident) = slot {
        let host = ptr::addr_of!(HOSTS).cast::<HostV1>().add(index);
        return Some((resident, (*host).owner));
    }
    None
}

/// Only the Core worker submits, cancels, and collects these requests.
pub(crate) fn submit(index: usize, action: Action) -> bool {
    let mailbox = &MAILBOXES[index];
    if mailbox.state.load(Ordering::Acquire) != IDLE {
        return false;
    }
    unsafe { mailbox.action.get().write(action) };
    mailbox.state.store(QUEUED, Ordering::Release);
    true
}

pub(crate) fn cancel(index: usize) -> bool {
    MAILBOXES[index]
        .state
        .compare_exchange(QUEUED, IDLE, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

pub(crate) fn take_result(index: usize) -> Option<Outcome> {
    let mailbox = &MAILBOXES[index];
    if mailbox.state.load(Ordering::Acquire) != FINISHED {
        return None;
    }
    let result = unsafe { mailbox.outcome.get().read() };
    mailbox.state.store(IDLE, Ordering::Release);
    Some(result)
}

unsafe extern "C" fn dispatch_ui(_timer: *mut c_void) {
    for (index, mailbox) in MAILBOXES.iter().enumerate() {
        if mailbox
            .state
            .compare_exchange(QUEUED, RUNNING, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let action = mailbox.action.get().read();
            mailbox.outcome.get().write(transition(index, action));
            mailbox.state.store(FINISHED, Ordering::Release);
        }
    }
    cube_pages::repaint();
    crate::homepage::repaint();
}

unsafe fn transition(index: usize, action: Action) -> Outcome {
    let slot = ptr::addr_of_mut!(SLOTS).cast::<Slot>().add(index);
    match (slot.read(), action) {
        (Slot::CleanupFailed, _) => Outcome::RestartRequired,
        (Slot::Active(_), Action::Enable(_)) => Outcome::Active,
        (Slot::Disabled, Action::Disable) => Outcome::Disabled,
        (Slot::Active(resident), Action::Disable) => {
            if (resident.deactivate)() != 0 {
                return Outcome::DeactivationFailed;
            }
            let host = ptr::addr_of!(HOSTS).cast::<HostV1>().add(index);
            crate::cube_input::remove(index,(*host).owner);
            cube_readouts::remove(index);
            release_system((*host).owner);
            slot.write(Slot::Disabled);
            cube_pages::mark_changed(index);
            Outcome::Disabled
        }
        (Slot::Disabled, Action::Enable(resident)) => {
            let Ok(owner) = NEXT_OWNER.try_update(Ordering::Relaxed, Ordering::Relaxed, |owner| {
                owner.checked_add(1)
            }) else {
                return Outcome::RestartRequired;
            };
            let host = ptr::addr_of_mut!(HOSTS).cast::<HostV1>().add(index);
            host.write(HostV1::new(owner, resident.resource_sampler));
            if crate::cube_input::activate(index,owner,resident,|| cube_readouts::activate(index, owner, resident, || (resident.activate)(host.cast()))) == 0 {
                slot.write(Slot::Active(resident));
                cube_pages::mark_changed(index);
                return Outcome::Active;
            }
            if (resident.deactivate)() != 0 {
                slot.write(Slot::CleanupFailed);
                return Outcome::RestartRequired;
            }
            Outcome::ActivationFailed
        }
    }
}
