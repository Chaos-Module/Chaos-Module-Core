use chaos_sdk::{
    ApiTable, DirectoryEntry, Header, Host, IdentityField, ModuleDescriptor, ABI_MISMATCH,
    ENTRY_DIRECTORY, ENTRY_FILE, INVALID, NO_SPACE, RESTART_REQUIRED, UNAVAILABLE,
};
use std::{
    ffi::c_void,
    sync::atomic::{AtomicUsize, Ordering},
};

#[path = "../core/src/modules.rs"]
mod modules;

fn identity(field: IdentityField, out: &mut [u8]) -> Result<usize, i32> {
    let value: &[u8] = match field {
        IdentityField::Model => b"Xiaomi Smart Band 10 Pro",
        IdentityField::Firmware => b"3.101.043",
    };
    out.get_mut(..value.len())
        .ok_or(NO_SPACE)?
        .copy_from_slice(value);
    Ok(value.len())
}

fn directory(offset: u32, rows: &mut [DirectoryEntry]) -> Result<usize, i32> {
    let entries = [(ENTRY_DIRECTORY, b"photos".as_slice()), (ENTRY_FILE, b"notes.txt")];
    let mut count = 0;
    for (row, (kind, name)) in rows.iter_mut().zip(entries.into_iter().skip(offset as usize)) {
        *row = DirectoryEntry::EMPTY;
        row.kind = kind;
        row.name[..name.len()].copy_from_slice(name);
        count += 1;
    }
    Ok(count)
}

unsafe extern "C" fn activate_sample(api: *const ApiTable, context: *mut c_void) -> i32 {
    let result = unsafe { Host::from_raw(api, context) }
        .and_then(|host| host.publish_text("Lifecycle sample"));
    result.err().unwrap_or(0)
}

unsafe extern "C" fn deactivate_sample() -> i32 {
    0
}

static SAMPLE: ModuleDescriptor =
    ModuleDescriptor::new("lifecycle_sample", activate_sample, deactivate_sample);

#[test]
fn file_management_and_lifecycle_sample_enable_and_disable_independently() {
    let mut registry = modules::Registry::<2>::with_directory(identity, directory);
    let files = &file_management::CHAOS_MODULE_DESCRIPTOR;
    unsafe { registry.register("lifecycle_sample", &SAMPLE) }.unwrap();
    unsafe { registry.register("file_management", files) }.unwrap();
    assert_eq!(registry.active_text("lifecycle_sample"), None);
    assert_eq!(registry.active_text("file_management"), None);
    assert_eq!(registry.set_enabled("file_management", true), Ok(true));
    assert_eq!(registry.set_enabled("lifecycle_sample", true), Ok(true));
    assert_eq!(registry.set_enabled("lifecycle_sample", true), Ok(false));
    assert_eq!(registry.active_text("lifecycle_sample"), Some("Lifecycle sample"));
    assert!(!registry.can_release_package("lifecycle_sample"));
    assert_eq!(
        registry.active_text("file_management"),
        Some("/data\nphotos/\nnotes.txt")
    );

    assert_eq!(registry.set_enabled("lifecycle_sample", false), Ok(true));
    assert_eq!(registry.set_enabled("lifecycle_sample", false), Ok(false));
    assert_eq!(registry.active_text("lifecycle_sample"), None);
    assert!(registry.can_release_package("lifecycle_sample"));
    assert!(registry.active_text("file_management").is_some());
    assert_eq!(registry.set_enabled("lifecycle_sample", true), Ok(true));
    assert_eq!(registry.active_text("lifecycle_sample"), Some("Lifecycle sample"));
}

#[test]
fn unavailable_directory_does_not_leave_an_active_module() {
    let mut registry = modules::Registry::<1>::new(identity);
    let files = &file_management::CHAOS_MODULE_DESCRIPTOR;
    unsafe { registry.register("file_management", files) }.unwrap();
    assert_eq!(registry.set_enabled("file_management", true), Err(UNAVAILABLE));
    assert_eq!(registry.active_text("file_management"), None);
    assert!(registry.can_release_package("file_management"));
}

static ROLLBACKS: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn fail_after_publish(api: *const ApiTable, context: *mut c_void) -> i32 {
    let host = unsafe { Host::from_raw(api, context) }.unwrap();
    host.publish_text("partial activation").unwrap();
    UNAVAILABLE
}

unsafe extern "C" fn rollback() -> i32 {
    ROLLBACKS.fetch_add(1, Ordering::Relaxed);
    0
}

static FAILING: ModuleDescriptor = ModuleDescriptor::new("failing", fail_after_publish, rollback);

#[test]
fn failed_activation_rolls_back_and_never_becomes_visible() {
    let mut registry = modules::Registry::<1>::new(identity);
    unsafe { registry.register("failing", &FAILING) }.unwrap();
    assert_eq!(registry.set_enabled("failing", true), Err(UNAVAILABLE));
    assert_eq!(registry.active_text("failing"), None);
    assert_eq!(registry.set_enabled("failing", false), Ok(false));
    assert_eq!(ROLLBACKS.load(Ordering::Relaxed), 1);
}

unsafe extern "C" fn refuse_stop() -> i32 {
    UNAVAILABLE
}

static CLEANUP_FAILURE: ModuleDescriptor =
    ModuleDescriptor::new("cleanup_failure", fail_after_publish, refuse_stop);

#[test]
fn package_removal_is_blocked_while_running_or_after_failed_cleanup() {
    let mut registry = modules::Registry::<2>::new(identity);
    let refuse = Box::leak(Box::new(ModuleDescriptor {
        header: SAMPLE.header,
        id: SAMPLE.id,
        activate: SAMPLE.activate,
        deactivate: Some(refuse_stop),
    }));
    unsafe { registry.register("lifecycle_sample", refuse) }.unwrap();
    unsafe { registry.register("cleanup_failure", &CLEANUP_FAILURE) }.unwrap();
    assert_eq!(registry.set_enabled("lifecycle_sample", true), Ok(true));
    assert_eq!(registry.set_enabled("lifecycle_sample", false), Err(UNAVAILABLE));
    assert_eq!(registry.active_text("lifecycle_sample"), Some("Lifecycle sample"));
    assert!(!registry.can_release_package("lifecycle_sample"));
    assert_eq!(
        registry.set_enabled("cleanup_failure", true),
        Err(RESTART_REQUIRED)
    );
    assert_eq!(registry.active_text("cleanup_failure"), None);
    assert!(!registry.can_release_package("cleanup_failure"));
    assert_eq!(
        registry.set_enabled("cleanup_failure", false),
        Err(RESTART_REQUIRED)
    );
}

static WRONG_ABI: ModuleDescriptor = ModuleDescriptor {
    header: Header { size: 0, abi: 0 },
    id: [0; 32],
    activate: None,
    deactivate: None,
};

unsafe extern "C" fn render_page(_: *const c_void, _: *mut c_void) -> i32 { 0 }
unsafe extern "C" fn close_page() {}
unsafe extern "C" fn page_module(api:*const ApiTable,context:*mut c_void)->i32 {
    let host=unsafe {Host::from_raw(api,context)}.unwrap();
    assert_eq!(host.register_page("组件测试",render_page,close_page),Ok(()));
    assert_eq!(host.register_page("重复",render_page,close_page),Err(-17));
    assert_eq!(host.register_page("bad\0title",render_page,close_page),Err(INVALID));
    0
}
unsafe extern "C" fn deactivate_page()->i32 {0}
static PAGE_MODULE:ModuleDescriptor=ModuleDescriptor::new("page_module",page_module,deactivate_page);

#[test]
fn page_registration_is_copied_and_visible_only_during_activation() {
    let mut registry=modules::Registry::<1>::new(identity);
    unsafe {registry.register("page_module",&PAGE_MODULE)}.unwrap();
    assert!(registry.active_page("page_module").is_none());
    registry.set_enabled("page_module",true).unwrap();
    let page=registry.active_page("page_module").unwrap();
    assert_eq!(&page.title[.."组件测试".len()],"组件测试".as_bytes());
    assert_eq!(page.title["组件测试".len()],0);
    registry.set_enabled("page_module",false).unwrap();
    assert!(registry.active_page("page_module").is_none());
}

#[test]
fn old_host_table_refuses_optional_ui_without_reading_its_suffix() {
    let api=ApiTable {header:Header::for_type::<ApiTable>(),read_identity:None,publish_text:None};
    let host=unsafe {Host::from_raw(&api,core::ptr::dangling_mut())}.unwrap();
    assert_eq!(host.register_page("Test",render_page,close_page),Err(UNAVAILABLE));
}

#[test]
fn incompatible_duplicate_or_over_capacity_modules_are_refused() {
    let mut registry = modules::Registry::<1>::new(identity);
    assert_eq!(
        unsafe { registry.register("lifecycle_sample", &WRONG_ABI) },
        Err(ABI_MISMATCH)
    );
    assert_eq!(
        unsafe { registry.register("unrelated", &SAMPLE) },
        Err(INVALID)
    );
    assert_eq!(unsafe { registry.register("lifecycle_sample", &SAMPLE) }, Ok(()));
    assert_eq!(unsafe { registry.register("lifecycle_sample", &SAMPLE) }, Err(-17));
    assert_eq!(
        unsafe { registry.register("failing", &FAILING) },
        Err(NO_SPACE)
    );
    assert_eq!(registry.set_enabled("missing", true), Err(UNAVAILABLE));
}
