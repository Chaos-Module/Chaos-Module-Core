//! Scoped text overrides for the firmware's own About page. Original callbacks
//! always build/populate first. Neither properties nor firmware identity change.
use crate::{generated_symbols::SYMBOLS, platform};
use core::ffi::c_void;
static mut OWNER: Option<u32> = None;
static mut VALUES: [[u8; 64]; 4] = [[0; 64]; 4];
static mut INSTALLED: bool = false;
type Signal = unsafe extern "C" fn(*mut c_void, u32, *mut c_void, *mut c_void) -> i32;
unsafe fn signal_slot() -> *mut u32 {
    (SYMBOLS.native_about_descriptor
        + core::mem::offset_of!(crate::app::FirmwarePageDescriptor, on_signal)) as *mut u32
}
unsafe extern "C" fn signal(
    page: *mut c_void,
    event: u32,
    data: *mut c_void,
    extra: *mut c_void,
) -> i32 {
    let original: Signal = core::mem::transmute(SYMBOLS.native_about_signal);
    let result = original(page, event, data, extra);
    // Both stock pages repopulate labels on locale signal 0x12. No label
    // handles survive callbacks; only read slots while the page has a root.
    if event == 0x12
        && !(*(page as *const crate::app::FirmwarePageDescriptor))
            .root_object
            .is_null()
    {
        apply();
    }
    result
}
type Create = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;
unsafe fn slot() -> *mut u32 {
    (SYMBOLS.native_about_descriptor
        + core::mem::offset_of!(crate::app::FirmwarePageDescriptor, on_create)) as *mut u32
}
unsafe fn apply() {
    let fields = [
        SYMBOLS.native_about_name_slot,
        SYMBOLS.native_about_model_slot,
        SYMBOLS.native_about_system_slot,
        SYMBOLS.native_about_version_slot,
    ];
    for (index, address) in fields.into_iter().enumerate() {
        if address == 0 || VALUES[index][0] == 0 {
            continue;
        }
        let label = (address as *const *mut c_void).read_volatile();
        if !label.is_null() {
            platform::lvx_label_set_text(label, VALUES[index].as_ptr());
        }
    }
}
unsafe extern "C" fn create(page: *mut c_void, root: *mut c_void, data: *mut c_void) -> i32 {
    let original: Create = core::mem::transmute(SYMBOLS.native_about_create);
    let result = original(page, root, data);
    #[cfg(chaos_lvgl8)]
    {
        // N67's native About has no OS branding value. Append a shared info
        // card below its last stock label, in the existing scroll container.
        let content = (SYMBOLS.native_about_content_slot as *const *mut u8).read_volatile();
        let last = (SYMBOLS.native_about_last_slot as *const *mut u8).read_volatile();
        if !content.is_null() && !last.is_null() && VALUES[2][0] != 0 {
            // Exact LVGL8 coordinates are int16 at object+20..26.
            let bottom = last.add(26).cast::<i16>().read() as i32;
            let top = content.add(22).cast::<i16>().read() as i32;
            let y = bottom - top + 20;
            if (0..=4096).contains(&y) {
                chaos_ui::info_card(
                    &crate::components::backend(),
                    content.cast(),
                    chaos_ui::InfoCardSpec {
                        y,
                        title: "手环系统\0".as_bytes(),
                        value: &VALUES[2],
                    },
                );
            }
        }
    }
    apply();
    result
}
pub unsafe fn set(owner: u32, field: u32, bytes: &[u8]) -> i32 {
    if field >= 4 || bytes.len() > 63 || bytes.contains(&0) {
        return -22;
    }
    let Ok(text) = core::str::from_utf8(bytes) else {
        return -22;
    };
    if text.chars().any(char::is_control) {
        return -22;
    }
    if OWNER.is_some_and(|id| id != owner) {
        return -16;
    }
    let descriptor = SYMBOLS.native_about_descriptor as *const crate::app::FirmwarePageDescriptor;
    if (*descriptor).page_id != SYMBOLS.native_about_page_id as u16 || (*descriptor).app_id != 0x16
    {
        return -19;
    }
    let current = slot().read_volatile();
    let replacement = create as *const () as u32 | 1;
    if !INSTALLED {
        if current != SYMBOLS.native_about_create as u32
            || signal_slot().read_volatile() != SYMBOLS.native_about_signal as u32
        {
            return -16;
        }
        signal_slot().write_volatile(signal as *const () as u32 | 1);
        slot().write_volatile(replacement);
        INSTALLED = true;
    } else if current != replacement {
        return -16;
    }
    OWNER = Some(owner);
    VALUES[field as usize].fill(0);
    VALUES[field as usize][..bytes.len()].copy_from_slice(bytes);
    0
}
pub unsafe fn remove(owner: u32) {
    if OWNER != Some(owner) {
        return;
    }
    if INSTALLED && slot().read_volatile() == create as *const () as u32 | 1 {
        slot().write_volatile(SYMBOLS.native_about_create as u32);
    }
    if INSTALLED && signal_slot().read_volatile() == signal as *const () as u32 | 1 {
        signal_slot().write_volatile(SYMBOLS.native_about_signal as u32);
    }
    VALUES = [[0; 64]; 4];
    OWNER = None;
    INSTALLED = false;
}
