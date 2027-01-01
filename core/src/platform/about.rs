//! Scoped text overrides for the firmware's own About page. Original callbacks
//! always build/populate first. Neither properties nor firmware identity change.
use crate::generated_symbols::SYMBOLS;
use core::ffi::c_void;
pub(crate) const PAGE_ID: u32 =
    (0x16 << 16) | crate::generated_symbols::SYMBOLS.native_about_page_id as u32;
static mut OWNER: Option<u32> = None;
static mut VALUES: [[u8; 64]; 4] = [[0; 64]; 4];
static mut INSTALLED: bool = false;
#[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
#[path = "about/shortcut.rs"]
mod shortcut;
#[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
pub(crate) use shortcut::install as install_shortcut;
// The P65 and v4 callbacks can return directly without setting a result register.
#[cfg(any(chaos_p67_v4, chaos_p65))]
type CallbackResult = ();
#[cfg(not(any(chaos_p67_v4, chaos_p65)))]
type CallbackResult = i32;
type Signal = unsafe extern "C" fn(*mut c_void, u32, *mut c_void, *mut c_void) -> CallbackResult;
unsafe fn signal_slot() -> *mut u32 {
    (SYMBOLS.native_about_descriptor
        + core::mem::offset_of!(crate::app::FirmwarePageDescriptor, on_signal)) as *mut u32
}
unsafe extern "C" fn signal(
    page: *mut c_void,
    event: u32,
    data: *mut c_void,
    extra: *mut c_void,
) -> CallbackResult {
    let original: Signal = core::mem::transmute(SYMBOLS.native_about_signal);
    let result = original(page, event, data, extra);
    // Stock pages repopulate labels on locale signal 0x12. No label
    // handles survive callbacks; only read slots while the page has a root.
    if event == 0x12
        && !page.is_null()
        && owns_callbacks()
        && !(*(page as *const crate::app::FirmwarePageDescriptor))
            .root_object
            .is_null()
    {
        apply();
    }
    result
}
type Create = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> CallbackResult;
unsafe fn slot() -> *mut u32 {
    (SYMBOLS.native_about_descriptor
        + core::mem::offset_of!(crate::app::FirmwarePageDescriptor, on_create)) as *mut u32
}
unsafe fn owns_callbacks() -> bool {
    INSTALLED
        && slot().read_volatile() == create as *const () as u32 | 1
        && signal_slot().read_volatile() == signal as *const () as u32 | 1
}
unsafe fn apply() {
    if matches!(OWNER, None) {
        return;
    }
    let width = if cfg!(chaos_p65) { 368 } else { 304 };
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
            // Native labels and neighbours are laid out only once by stock
            // create. Keep native font/handlers while making height explicit.
            chaos_ui::fit_existing_label(
                &crate::components::backend(),
                label,
                &VALUES[index],
                chaos_ui::ExistingLabelLayout {
                    width,
                    wrap_width: width,
                    font_size: 32,
                    line_height: 42,
                    bottom_padding: 8,
                },
            );
        }
    }
    reflow();
}

unsafe fn reflow() {
    // Exact layouts recovered from each AP's original population routine.
    // Each value follows its title in memory, independent of display order.
    #[cfg(chaos_p67_v4)]
    let (first, titles, alignment, group_gap, value_gap) =
        (0x08, [0x10, 0x20, 0x28, 0x18, 0x30], 14, 20, 0);
    #[cfg(chaos_p65)]
    let (first, titles, alignment, group_gap, value_gap) =
        (0x0c, [0x1c, 0x2c, 0x3c, 0x4c, 0x24], 13, 24, 8);
    #[cfg(not(any(chaos_lvgl8, chaos_p67_v4, chaos_p65)))]
    let (first, titles, alignment, group_gap, value_gap) =
        (0x0c, [0x14, 0x2c, 0x24, 0x1c, 0x44], 14, 20, 0);
    #[cfg(chaos_lvgl8)]
    let (first, titles, alignment, group_gap, value_gap) =
        (0x0c, [0x14, 0x1c, 0x24, 0x30, 0x40], 13, 15, 5);
    let base = SYMBOLS.native_about_name_slot - (first + 4);
    let align: unsafe extern "C" fn(*mut c_void, *mut c_void, u32, i32, i32) =
        core::mem::transmute(SYMBOLS.native_about_align_to);
    let object = |offset: usize| ((base + offset) as *const *mut c_void).read_volatile();
    let mut previous = object(first);
    for (offset, gap) in core::iter::once((first + 4, value_gap)).chain(
        titles
            .into_iter()
            .flat_map(|title| [(title, group_gap), (title + 4, value_gap)]),
    ) {
        let current = object(offset);
        if !current.is_null() && !previous.is_null() {
            align(current, previous, alignment, 0, gap);
        }
        if !current.is_null() {
            previous = current;
        }
    }
    #[cfg(any(chaos_lvgl8, chaos_p67_v4, chaos_p65))]
    {
        // The native trailing menu is part of the same flow on these targets.
        #[cfg(chaos_p65)]
        let footer = object(0x54);
        #[cfg(chaos_p67_v4)]
        let footer = object(0x38);
        #[cfg(chaos_lvgl8)]
        let footer = object(0x48);
        if !footer.is_null() && !previous.is_null() {
            align(footer, previous, 14, 0, group_gap);
            #[cfg(chaos_lvgl8)]
            {
                let update: unsafe extern "C" fn(*mut c_void) =
                    core::mem::transmute(SYMBOLS.native_about_update_layout);
                update(footer);
            }
        }
    }
}
unsafe extern "C" fn create(
    page: *mut c_void,
    root: *mut c_void,
    data: *mut c_void,
) -> CallbackResult {
    let original: Create = core::mem::transmute(SYMBOLS.native_about_create);
    let result = original(page, root, data);
    if root.is_null() || !owns_callbacks() {
        return result;
    }
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    shortcut::attach();
    apply();
    #[cfg(chaos_lvgl8)]
    {
        // N67's native About has no OS branding value. Append a shared info
        // card below its trailing menu, in the existing scroll container.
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
    if let Err(error) = ensure_installed() {
        return error;
    }
    OWNER = Some(owner);
    VALUES[field as usize].fill(0);
    VALUES[field as usize][..bytes.len()].copy_from_slice(bytes);
    0
}
unsafe fn ensure_installed() -> Result<(), i32> {
    let descriptor = SYMBOLS.native_about_descriptor as *const crate::app::FirmwarePageDescriptor;
    if (*descriptor).page_id != SYMBOLS.native_about_page_id as u16 || (*descriptor).app_id != 0x16
    {
        return Err(-19);
    }
    let current = slot().read_volatile();
    let replacement = create as *const () as u32 | 1;
    if !INSTALLED {
        if current != SYMBOLS.native_about_create as u32
            || signal_slot().read_volatile() != SYMBOLS.native_about_signal as u32
        {
            return Err(-16);
        }
        signal_slot().write_volatile(signal as *const () as u32 | 1);
        slot().write_volatile(replacement);
        INSTALLED = true;
    } else if !owns_callbacks() {
        return Err(-16);
    }
    Ok(())
}
pub unsafe fn remove(owner: u32) {
    if OWNER != Some(owner) {
        return;
    }
    VALUES = [[0; 64]; 4];
    OWNER = None;
    #[cfg(any(chaos_application_service, chaos_p65, chaos_n67))]
    if shortcut::registered() {
        return;
    }
    if INSTALLED && slot().read_volatile() == create as *const () as u32 | 1 {
        slot().write_volatile(SYMBOLS.native_about_create as u32);
    }
    if INSTALLED && signal_slot().read_volatile() == signal as *const () as u32 | 1 {
        signal_slot().write_volatile(SYMBOLS.native_about_signal as u32);
    }
    INSTALLED = false;
}
