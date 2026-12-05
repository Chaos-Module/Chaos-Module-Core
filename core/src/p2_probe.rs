//! Core delivery manager and entry-triggered plugin filesystem discovery.

use crate::{
    generated_symbols::FS_O_NOFOLLOW,
    io,
    modules::Registry,
    plugin_files::{self,Entry as FileEntry,Snapshot,State as FileState,NO_APPROVAL},
    platform::{
        self, directory,
        native_modules::{self, LoadError},
    },
};
use chaos_sdk::{
    IdentityField, ModuleDescriptor, MAX_ID, MAX_TEXT, NO_SPACE, RESTART_REQUIRED, UNAVAILABLE,
};
use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering},
};
use sha2::{Digest, Sha256};

#[derive(Clone,Copy)]
struct Approved<'a> {
    id: &'static str,
    version: &'static [u8],
    title: &'static [u8],
    author: &'static [u8],
    path: &'a [u8],
    package: &'a [u8],
    inbox: &'a [u8],
    stage: &'a [u8],
    name: &'static [u8],
    length: usize,
    digest: [u8; 32],
}

include!(env!("CHAOS_P2_SPECS"));

const REQUEST: &[u8] = b"/data/chaos/p2.request\0";
const RESULT: &[u8] = b"/data/chaos/p2.result\0";
const RESULT_STAGE: &[u8] = b"/data/chaos/p2.result.stage\0";
const CATALOG: &[u8] = b"/data/chaos/p2.catalog\0";
const CATALOG_STAGE: &[u8] = b"/data/chaos/p2.catalog.stage\0";
const TOKEN_LEN: usize = 16;
const COUNT: usize = APPROVED.len();
const POLL_US: u32 = 1_000_000;
const UI_POLL_MS: u32 = 150;
const CREATE_STAGE: i32 =
    platform::O_WRONLY | platform::O_CREAT | platform::O_TRUNC | FS_O_NOFOLLOW;

static STARTED: AtomicBool = AtomicBool::new(false);
static UI_REQUEST: AtomicPtr<UiRequest> = AtomicPtr::new(ptr::null_mut());
static UI_DONE: AtomicBool = AtomicBool::new(false);
static REFRESH:AtomicU32=AtomicU32::new(0);
static ENABLE:AtomicUsize=AtomicUsize::new(NO_APPROVAL);
static mut ENABLED:bool=true;
static mut ENABLE_ENTRY:FileEntry=FileEntry::EMPTY;
static mut SNAPSHOT:Snapshot=Snapshot::EMPTY;
static mut REGISTRY: Registry<COUNT> =
    Registry::with_directory(read_identity, directory::read_data_directory)
        .with_page_directory(directory::read_page_directory)
        .with_page_directory_at(directory::read_page_directory_at);

#[derive(Clone, Copy)]
enum Action {
    Enable,
    Disable,
    Status,
    Refresh,
}

#[derive(Clone, Copy)]
enum Residency {
    Unloaded,
    Registered,
    RestartRequired,
}

#[derive(Clone, Copy)]
struct Slot {
    residency: Residency,
    active: bool,
    failed:bool,
    folder:[u8;plugin_files::MAX_FOLDER+1],
}

// Worker-owned bounded residency state stays out of the 8KiB task stack.
static mut SLOTS:[Slot;COUNT]=[Slot {residency:Residency::Unloaded,active:false,
    failed:false,folder:[0;plugin_files::MAX_FOLDER+1]};COUNT];

struct Preview {
    bytes: [u8; MAX_TEXT],
    len: usize,
}

impl Preview {
    const EMPTY: Self = Self {
        bytes: [0; MAX_TEXT],
        len: 0,
    };
}

struct UiRequest {
    id: &'static str,
    action: Action,
    descriptor: *const ModuleDescriptor,
    result: Result<(), i32>,
    preview: Preview,
    snapshot:*const Snapshot,
    generation:u32,
}

pub(crate) fn request_refresh()->u32 {REFRESH.fetch_add(1,Ordering::AcqRel).wrapping_add(1)}
// Single UI producer. The worker releases the mailbox only after copying the
// complete entry, so a refresh cannot change the selected source directory.
pub(crate) fn request_enabled(entry:&FileEntry,enabled:bool)->bool {
    if entry.approved>=COUNT || ENABLE.load(Ordering::Acquire)!=NO_APPROVAL {return false;}
    unsafe {ENABLE_ENTRY=*entry;ENABLED=enabled;}
    ENABLE.store(entry.approved,Ordering::Release);
    true
}

struct InstalledPaths {elf:plugin_files::Path,package:plugin_files::Path,
    inbox:plugin_files::Path,stage:plugin_files::Path}
impl InstalledPaths {
    fn new(folder:&[u8])->Option<Self> {
        Some(Self {elf:plugin_files::Path::new(folder,false)?,package:plugin_files::Path::new(folder,true)?,
            inbox:plugin_files::Path::with_suffix(folder,b"/module.elf.incoming")?,
            stage:plugin_files::Path::with_suffix(folder,b"/module.elf.stage")?})
    }
    fn bind<'a>(&'a self,module:&Approved)->Approved<'a> {
        Approved {path:self.elf.as_bytes(),package:self.package.as_bytes(),
            inbox:self.inbox.as_bytes(),stage:self.stage.as_bytes(),..*module}
    }
}

pub(crate) unsafe fn start() {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let timer = platform::lv_timer_create(dispatch_ui, UI_POLL_MS, ptr::null_mut());
    if timer.is_null() {
        return;
    }
    if native_modules::spawn(b"chaos.p2\0", worker) <= 0 {
        platform::lv_timer_del(timer);
    }
}

extern "C" fn worker(_argc: i32, _argv: *mut *mut u8) -> i32 {
    let slots=unsafe {&mut *ptr::addr_of_mut!(SLOTS)};
    let mut advertised = false;
    let mut scanned=0;
    loop {
        if !advertised {
            advertised = publish_file(CATALOG_STAGE, CATALOG, CATALOG_CONTENT);
        }
        let selected=ENABLE.load(Ordering::Acquire);
        if selected<COUNT {
            let (entry,enabled)=unsafe {(ENABLE_ENTRY,ENABLED)};
            ENABLE.store(NO_APPROVAL,Ordering::Release);
            let folder=&entry.id[..entry.id.iter().position(|b|*b==0).unwrap_or(entry.id.len())];
            let paths=InstalledPaths::new(folder).unwrap();
            let module=paths.bind(&APPROVED[selected]);
            let mut preview=Preview::EMPTY;
            let status=if enabled {enable_module(&module,&mut slots[selected],&mut preview)}else{stop_module(&module,&mut slots[selected])};
            if matches!(status,"active"|"already_active"|"active_cleanup_pending") {slots[selected].folder=entry.id;}
            slots[selected].failed=!matches!(status,"active"|"already_active"|"active_cleanup_pending"|"disabled");
            request_refresh();
        }
        let generation=REFRESH.load(Ordering::Acquire);
        if generation!=scanned {
            scan_plugins(slots,generation);
            scanned=generation;
        }
        let mut input = [0; TOKEN_LEN + 1 + 7 + 1 + MAX_ID + 2];
        let count =
            unsafe { io::chaos_fs_read(REQUEST.as_ptr(), input.as_mut_ptr(), input.len() as u32) };
        if count > 0 && native_modules::unlink_if_present(REQUEST) {
            if let Some((token, action, index)) = parse_request(&input[..count as usize]) {
                let Some(index) = index else {
                    write_statuses(token, slots);
                    native_modules::delay(POLL_US);
                    continue;
                };
                let folder=&slots[index].folder;
                let paths=InstalledPaths::new(&folder[..folder.iter().position(|b|*b==0).unwrap_or(folder.len())]);
                let installed=paths.as_ref().map(|p|p.bind(&APPROVED[index]));
                let module = installed.as_ref().unwrap_or(&APPROVED[index]);
                let mut preview = Preview::EMPTY;
                let status = match action {
                    Action::Enable => enable_module(module, &mut slots[index], &mut preview),
                    Action::Disable => disable_module(module, &mut slots[index]),
                    Action::Status => module_status(module, &slots[index], Some(&mut preview)),
                    Action::Refresh=>unreachable!(),
                };
                write_result(token, module.id, status, &preview);
                if !matches!(action,Action::Status) {request_refresh();}
            }
        }
        native_modules::delay(POLL_US);
    }
}

fn parse_request(request: &[u8]) -> Option<(&[u8; TOKEN_LEN], Action, Option<usize>)> {
    let mut fields = request.strip_suffix(b"\n")?.split(|&byte| byte == b' ');
    let token: &[u8; TOKEN_LEN] = fields.next()?.try_into().ok()?;
    if !token
        .iter()
        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))
    {
        return None;
    }
    let action = match fields.next()? {
        b"enable" => Action::Enable,
        b"disable" => Action::Disable,
        b"status" => Action::Status,
        _ => return None,
    };
    let id = fields.next()?;
    if fields.next().is_some() {
        return None;
    }
    if matches!(action, Action::Status) && id == b"*" {
        return Some((token, action, None));
    }
    let index = APPROVED
        .iter()
        .position(|module| module.id.as_bytes() == id)?;
    Some((token, action, Some(index)))
}

fn enable_module(module: &Approved, slot: &mut Slot, preview: &mut Preview) -> &'static str {
    if matches!(slot.residency, Residency::RestartRequired) {
        return "restart_required";
    }
    if slot.active {
        return if native_modules::unlink_if_present(module.inbox) {
            "already_active"
        } else {
            "active_cleanup_pending"
        };
    }

    if let Err(status) = stage_upload(module).or_else(|status| {
        if status=="delivery_required" {stage_installed(module)}else{Err(status)}
    }) {
        return status;
    }
    if !native_modules::rename_path(module.stage, module.path) {
        return cleanup_status(module.stage, "deployment_failed");
    }

    let mut descriptor = ptr::null();
    if matches!(slot.residency, Residency::Unloaded) {
        match unsafe { native_modules::load(module.path, module.name) } {
            Ok(loaded) => descriptor = loaded,
            Err(LoadError::Failed) => return cleanup_status(module.path, "load_failed"),
            Err(LoadError::BadDescriptor) => {
                slot.residency = Residency::RestartRequired;
                return "restart_required";
            }
        }
    }

    let request = run_on_ui(module.id, Action::Enable, descriptor);
    if request.result == Err(RESTART_REQUIRED) {
        slot.residency = Residency::RestartRequired;
        return "restart_required";
    }

    slot.residency = Residency::Registered;
    if request.result.is_err() {
        return cleanup_status(module.path, "activation_failed");
    }
    slot.active = true;
    *preview = request.preview;
    "active"
}

fn stop_module(module: &Approved, slot: &mut Slot) -> &'static str {
    if matches!(slot.residency, Residency::RestartRequired) {
        return "restart_required";
    }
    if slot.active {
        let request = run_on_ui(module.id, Action::Disable, ptr::null());
        if request.result.is_err() {
            return "stop_failed";
        }
        slot.active = false;
    }
    "disabled"
}

fn disable_module(module:&Approved,slot:&mut Slot)->&'static str {
    let status=stop_module(module,slot);
    if status!="disabled" {return status;}
    let removed = native_modules::unlink_if_present(module.path)
        & native_modules::unlink_if_present(module.stage)
        & native_modules::unlink_if_present(module.inbox);
    if removed {
        "disabled"
    } else {
        "cleanup_pending"
    }
}

fn module_status(module: &Approved, slot: &Slot, preview: Option<&mut Preview>) -> &'static str {
    if matches!(slot.residency, Residency::RestartRequired) {
        return "restart_required";
    }
    if slot.active {
        if let Some(preview) = preview {
            *preview = run_on_ui(module.id, Action::Status, ptr::null()).preview;
        }
        return "active";
    }
    for path in [module.path, module.stage, module.inbox] {
        let fd = unsafe { platform::fs_open(path.as_ptr(), platform::O_RDONLY | FS_O_NOFOLLOW, 0) };
        if native_modules::missing_file(fd) {
            continue;
        }
        return if fd >= 0 && unsafe { platform::fs_close(fd) } == 0 {
            "inactive_with_files"
        } else {
            "status_unavailable"
        };
    }
    "disabled"
}

fn stage_upload(module: &Approved) -> Result<(), &'static str> {
    if !native_modules::unlink_if_present(module.stage) {
        return Err("cleanup_pending");
    }
    let input =
        unsafe { platform::fs_open(module.inbox.as_ptr(), platform::O_RDONLY | FS_O_NOFOLLOW, 0) };
    if native_modules::missing_file(input) {
        return Err("delivery_required");
    }
    if input < 0 {
        return Err("delivery_failed");
    }
    let output = unsafe { platform::fs_open(module.stage.as_ptr(), CREATE_STAGE, 0o600) };
    let copied = if output < 0 {
        Err("delivery_failed")
    } else {
        copy_upload(module.length, input, output)
    };
    let input_closed = unsafe { platform::fs_close(input) } == 0;
    let output_closed = output < 0 || unsafe { platform::fs_close(output) } == 0;
    let consumed = native_modules::unlink_if_present(module.inbox);
    let result = if !consumed {
        Err("cleanup_pending")
    } else if !input_closed || !output_closed {
        Err("delivery_failed")
    } else {
        copied.and_then(|()| verify_stage(module))
    };
    result.map_err(|status| cleanup_status(module.stage, status))
}

fn cleanup_status(path: &[u8], status: &'static str) -> &'static str {
    if native_modules::unlink_if_present(path) {
        status
    } else {
        "cleanup_pending"
    }
}

fn copy_upload(expected: usize, input: i32, output: i32) -> Result<(), &'static str> {
    let mut buffer = [0u8; 512];
    let mut total = 0;
    loop {
        let count =
            unsafe { platform::fs_read(input, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
        if count == 0 {
            return if total == expected {
                Ok(())
            } else {
                Err("unverified")
            };
        }
        if count < 0 || count as usize > buffer.len() {
            return Err("delivery_failed");
        }
        let count = count as usize;
        if count > expected - total {
            return Err("unverified");
        }
        let bytes = &buffer[..count];
        if !unsafe { io::fs_write_all(output, bytes) } {
            return Err("delivery_failed");
        }
        total += count;
    }
}

fn verify_stage(module: &Approved) -> Result<(), &'static str> {
    verify_path(module,module.stage,false)
}

fn verify_path(module:&Approved,path:&[u8],package:bool)->Result<(), &'static str> {
    let (length,digest)=fingerprint(path,package,module.length)?;
    if length==module.length && digest==module.digest {Ok(())}else{Err("unverified")}
}

fn fingerprint(path:&[u8],package:bool,limit:usize)->Result<(usize,[u8;32]), &'static str> {
    let fd=unsafe {platform::fs_open(path.as_ptr(),platform::O_RDONLY|FS_O_NOFOLLOW,0)};
    if fd < 0 {
        return Err("delivery_failed");
    }
    if package && !skip_package(fd) {unsafe {platform::fs_close(fd);};return Err("unverified");}
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 512];
    let mut total = 0;
    let result = loop {
        let count =
            unsafe { platform::fs_read(fd, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
        if count == 0 {
            break Ok((total,hash.finalize().into()));
        }
        if count < 0 || count as usize > buffer.len() {
            break Err("delivery_failed");
        }
        let count = count as usize;
        if count > limit - total {
            break Err("unverified");
        }
        total += count;
        hash.update(&buffer[..count]);
    };
    if unsafe { platform::fs_close(fd) } != 0 {
        return Err("delivery_failed");
    }
    result
}

fn read_exact(fd:i32,buffer:&mut [u8])->bool {
    let mut done=0;
    while done<buffer.len() {
        let count=unsafe {platform::fs_read(fd,buffer[done..].as_mut_ptr().cast(),(buffer.len()-done) as u32)};
        if count<=0 || count as usize>buffer.len()-done {return false;}
        done+=count as usize;
    }
    true
}
fn skip_package(fd:i32)->bool {
    let mut header=[0;8];
    if !read_exact(fd,&mut header) || &header[..4]!=b"CHM1" {return false;}
    let mut left=u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
    if left==0 || left>4096 {return false;}
    let mut bytes=[0;256];
    while left>0 {
        let count=left.min(bytes.len());
        if !read_exact(fd,&mut bytes[..count]) {return false;}
        left-=count;
    }
    true
}
fn open_installed(module:&Approved)->Result<(i32,bool), &'static str> {
    let fd=unsafe {platform::fs_open(module.path.as_ptr(),platform::O_RDONLY|FS_O_NOFOLLOW,0)};
    if fd>=0 {return Ok((fd,false));}
    if !native_modules::missing_file(fd) {return Err("delivery_failed");}
    let fd=unsafe {platform::fs_open(module.package.as_ptr(),platform::O_RDONLY|FS_O_NOFOLLOW,0)};
    if fd>=0 {Ok((fd,true))}else if native_modules::missing_file(fd) {Err("delivery_required")}else{Err("delivery_failed")}
}
fn stage_installed(module:&Approved)->Result<(), &'static str> {
    let (input,package)=open_installed(module)?;
    let mut result=Err("unverified");
    if !package || skip_package(input) {
        let output=unsafe {platform::fs_open(module.stage.as_ptr(),CREATE_STAGE,0o600)};
        if output>=0 {
            result=copy_upload(module.length,input,output);
            if unsafe {platform::fs_close(output)}!=0 {result=Err("delivery_failed");}
        }else{result=Err("delivery_failed");}
    }
    if unsafe {platform::fs_close(input)}!=0 {result=Err("delivery_failed");}
    result.and_then(|()|verify_stage(module)).map_err(|status|cleanup_status(module.stage,status))
}

fn scan_plugins(slots:&[Slot],generation:u32) {
    // Worker-only buffer; the UI borrows it until submit_ui returns, then owns
    // its own copy. No filesystem/hash operations run on the UI owner.
    let snapshot=unsafe {&mut *ptr::addr_of_mut!(SNAPSHOT)};
    snapshot.len=0;snapshot.error=false;snapshot.truncated=false;
    let result=directory::visit_directory(plugin_files::ROOT,512,|entry| {
        let Some(id)=entry.name_bytes() else{return true;};
        if entry.kind!=chaos_sdk::ENTRY_DIRECTORY || !plugin_files::valid_folder(id) {return true;}
        let path=plugin_files::Path::new(id,false).unwrap();
        let package=plugin_files::Path::new(id,true).unwrap();
        let mut selected_package=false;
        let mut fd=unsafe {platform::fs_open(path.as_bytes().as_ptr(),platform::O_RDONLY|FS_O_NOFOLLOW,0)};
        if fd<0 && native_modules::missing_file(fd) {
            selected_package=true;
            fd=unsafe {platform::fs_open(package.as_bytes().as_ptr(),platform::O_RDONLY|FS_O_NOFOLLOW,0)};
        }
        if fd<0 && native_modules::missing_file(fd) {return true;}
        let closed=fd>=0 && unsafe {platform::fs_close(fd)}==0;
        if snapshot.len==plugin_files::LIMIT {snapshot.truncated=true;return false;}
        let selected=if selected_package {package.as_bytes()}else{path.as_bytes()};
        // Folder names are not SDK IDs. Recognize renamed imports only by an
        // exact approved payload, never by normalizing punctuation or metadata.
        let approved=APPROVED.iter().position(|module|module.id.as_bytes()==id)
            .or_else(||slots.iter().position(|slot|slot.folder[..id.len()]==*id && slot.folder[id.len()]==0))
            .or_else(|| {
                if !closed {return None;}
                let limit=APPROVED.iter().map(|module|module.length).max().unwrap_or(0);
                let (length,digest)=fingerprint(selected,selected_package,limit).ok()?;
                APPROVED.iter().position(|module|module.length==length && module.digest==digest)
            });
        let mut view=FileEntry::EMPTY;
        view.id[..id.len()].copy_from_slice(id);
        view.state=if !closed {FileState::Invalid}else{FileState::Unapproved};
        if let Some(index)=approved {
            view.approved=index;
            view.version=APPROVED[index].version;
            view.title=APPROVED[index].title;view.author=APPROVED[index].author;
            view.state=if matches!(slots[index].residency,Residency::RestartRequired) {FileState::RestartRequired}
            else if !closed || verify_path(&APPROVED[index],
                if selected_package {package.as_bytes()}else{path.as_bytes()},selected_package).is_err() {FileState::Invalid}
            else if slots[index].active {FileState::Active}
            else if slots[index].failed {FileState::Failed}
            else{FileState::Ready};
        }
        snapshot.entries[snapshot.len]=view;snapshot.len+=1;
        true
    });
    if let Err(error)=result {
        if error==-28 {snapshot.truncated=true;}else if error!=-2 {snapshot.error=true;snapshot.len=0;}
    }
    // Refuse ambiguous copies of one identity rather than depending on readdir
    // order. Unknown files remain independent, non-executable entries.
    for left in 0..snapshot.len {
        for right in left+1..snapshot.len {
            if snapshot.entries[left].approved!=NO_APPROVAL && snapshot.entries[left].approved==snapshot.entries[right].approved {
                snapshot.entries[left].state=FileState::Duplicate;
                snapshot.entries[right].state=FileState::Duplicate;
            }
        }
    }
    // Bounded selection sort avoids compiler-generated memmove helpers in this
    // no_std loading unit. At most 64 entries are copied, with no allocator.
    for left in 0..snapshot.len {
        for right in left+1..snapshot.len {
            if snapshot.entries[right].id<snapshot.entries[left].id {
                snapshot.entries.swap(left,right);
            }
        }
    }
    let mut request=UiRequest {id:"",action:Action::Refresh,descriptor:ptr::null(),
        result:Ok(()),preview:Preview::EMPTY,snapshot,generation};
    submit_ui(&mut request);
}

fn run_on_ui(id: &'static str, action: Action, descriptor: *const ModuleDescriptor) -> UiRequest {
    let mut request = UiRequest {
        id,
        action,
        descriptor,
        result: Err(UNAVAILABLE),
        preview: Preview::EMPTY,
        snapshot:ptr::null(),generation:0,
    };
    submit_ui(&mut request);
    request
}

fn submit_ui(request:&mut UiRequest) {
    // Only the worker owns the request storage. It lends exclusive access to
    // the UI callback and waits for that borrow to end before accessing it.
    UI_DONE.store(false, Ordering::Relaxed);
    UI_REQUEST.store(request, Ordering::Release);
    while !UI_DONE.load(Ordering::Acquire) {
        native_modules::delay(50_000);
    }
}

unsafe extern "C" fn dispatch_ui(_timer: *mut c_void) {
    let request = UI_REQUEST.swap(ptr::null_mut(), Ordering::AcqRel);
    if request.is_null() {
        return;
    }
    let request = &mut *request;
    if matches!(request.action,Action::Refresh) {
        if !request.snapshot.is_null() {crate::plugin_pages::apply_scan(&*request.snapshot,request.generation);}
        UI_DONE.store(true,Ordering::Release);return;
    }
    let registry = &mut *ptr::addr_of_mut!(REGISTRY);
    let page_index = APPROVED.iter().position(|module| module.id==request.id);
    if matches!(request.action,Action::Disable) {
        if let Some(index)=page_index {crate::plugin_pages::close(index);}
    }
    request.result = if !request.descriptor.is_null()
        && registry.register(request.id, &*request.descriptor).is_err()
    {
        Err(RESTART_REQUIRED)
    } else {
        match request.action {
            Action::Enable => registry.set_enabled(request.id, true).map(|_| ()),
            Action::Disable => registry.set_enabled(request.id, false).map(|_| ()),
            Action::Status => Ok(()),
            Action::Refresh=>unreachable!(),
        }
    };
    if !matches!(request.action,Action::Status) {
        if let Some(index)=page_index {
            crate::plugin_pages::set(index,registry.active_page(request.id));
        }
    }
    if request.result.is_ok() && !matches!(request.action, Action::Disable) {
        if let Some(text) = registry.active_text(request.id) {
            request.preview.bytes[..text.len()].copy_from_slice(text.as_bytes());
            request.preview.len = text.len();
        }
    }
    UI_DONE.store(true, Ordering::Release);
}

fn write_result(token: &[u8; TOKEN_LEN], id: &str, status: &str, preview: &Preview) {
    let mut record = [0; TOKEN_LEN + MAX_ID + MAX_TEXT + 48];
    let mut end = 0;
    for bytes in [
        token.as_slice(),
        b" ",
        id.as_bytes(),
        b" ",
        status.as_bytes(),
        b"\n",
        &preview.bytes[..preview.len],
    ] {
        record[end..end + bytes.len()].copy_from_slice(bytes);
        end += bytes.len();
    }
    publish_result(&record[..end]);
}

fn write_statuses(token: &[u8; TOKEN_LEN], slots: &[Slot]) {
    const HEADER: &[u8] = b" * statuses\n";
    let mut record = [0; TOKEN_LEN + HEADER.len() + COUNT * (MAX_ID + 32)];
    record[..TOKEN_LEN].copy_from_slice(token);
    record[TOKEN_LEN..TOKEN_LEN + HEADER.len()].copy_from_slice(HEADER);
    let mut end = TOKEN_LEN + HEADER.len();
    for (module, slot) in APPROVED.iter().zip(slots) {
        let status = module_status(module, slot, None);
        for bytes in [module.id.as_bytes(), b" ", status.as_bytes(), b"\n"] {
            record[end..end + bytes.len()].copy_from_slice(bytes);
            end += bytes.len();
        }
    }
    publish_result(&record[..end]);
}

fn publish_result(contents: &[u8]) {
    while !publish_file(RESULT_STAGE, RESULT, contents) {
        native_modules::delay(POLL_US);
    }
}

fn publish_file(stage: &[u8], destination: &[u8], contents: &[u8]) -> bool {
    if !native_modules::unlink_if_present(stage) {
        return false;
    }
    let fd = unsafe { platform::fs_open(stage.as_ptr(), CREATE_STAGE, 0o600) };
    if fd < 0 {
        return false;
    }
    let wrote = unsafe { io::fs_write_all(fd, contents) };
    let closed = unsafe { platform::fs_close(fd) } == 0;
    wrote && closed && native_modules::rename_path(stage, destination)
}

fn read_identity(field: IdentityField, out: &mut [u8]) -> Result<usize, i32> {
    let mut value = [0; 256];
    let found = match field {
        IdentityField::Model => platform::runtime_model(&mut value),
        IdentityField::Firmware => platform::runtime_property(b"ro.build.version\0", &mut value),
    };
    if !found {
        return Err(UNAVAILABLE);
    }
    let length = value
        .iter()
        .position(|&byte| byte == 0)
        .ok_or(UNAVAILABLE)?;
    let target = out.get_mut(..length).ok_or(NO_SPACE)?;
    target.copy_from_slice(&value[..length]);
    Ok(length)
}
