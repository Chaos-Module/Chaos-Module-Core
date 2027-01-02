// SPDX-License-Identifier: Apache-2.0
//! One native notification per successful resident registration. Defer until
//! the launcher has returned and the initial activity transition has started.
use crate::{generated_symbols::SYMBOLS, platform};
use core::{ffi::c_void, mem, ptr};

const WORDS: usize = if cfg!(chaos_p67_v4) { 28 } else { 22 };

#[repr(C, align(8))]
struct Record([u32; WORDS]);

// The native list borrows its context across activity changes. Core remains
// resident until reboot. No callbacks or page handles are attached.
static mut CONTEXT: [u32; 8] = [0; 8];

pub(super) unsafe fn schedule() {
    platform::lv_timer_create(post, 1200, ptr::null_mut());
}

unsafe extern "C" fn post(timer: *mut c_void) {
    if timer.is_null() {
        return;
    }
    // The periodic timer is already owned by the UI loop. Let the one
    // existing timer retry after the visible startup batch, not over it.
    #[cfg(all(chaos_n67, feature = "cube-intake"))]
    if crate::homepage::showing_initialization() {
        return;
    }
    platform::lv_timer_del(timer);
    let mut record = Record([0; WORDS]);
    let words = &mut record.0;
    // Local namespace, stable group and one message identity per boot.
    words[..3].copy_from_slice(&[0x4348414f, 0x80004353, 1]);
    words[3] = super::DISPLAY_NAME.as_ptr() as u32;
    words[4] = "加载完成\0".as_ptr() as u32;
    let (body, icon, reminder, context) = if cfg!(chaos_p67_v4) {
        (6, 8, 101, 26)
    } else {
        (5, 7, 80, 21)
    };
    // N67 uses the image's intrinsic size at x=23. Both labels start at
    // x=83, so the stock 48px notification slot leaves a 12px gap.
    #[cfg(chaos_n67)]
    let (message, image) = ("Chaos-Core\0", crate::components::asset!("notice_icon.bin").as_ptr());
    #[cfg(not(chaos_n67))]
    let (message, image) = ("Chaos-Core已加载，现已可用。\0", super::APP_DESC.launcher_icon_resource);
    words[body] = message.as_ptr() as u32;
    words[icon] = image as u32;
    words[icon + 1] = words[icon];
    words[reminder / 4] = 1 << (8 * (reminder % 4));
    words[context] = ptr::addr_of_mut!(CONTEXT) as u32;
    let insert: unsafe extern "C" fn(*const Record) = mem::transmute(SYMBOLS.notification_insert);
    insert(&record);
}
