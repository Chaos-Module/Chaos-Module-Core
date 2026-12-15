//! Provider readouts stay above Tools. Pinned actions stay between the
//! Tools heading and the permanent More entry, and return to Home on exit.
use super::*;
use crate::cards::{self, Section, Source};
use crate::cube_intake::COUNT;

static mut LINKS: [*mut c_void; COUNT] = [ptr::null_mut(); COUNT];

pub(super) unsafe fn clear() {
    (&mut *ptr::addr_of_mut!(LINKS)).fill(ptr::null_mut());
}

pub(super) unsafe fn mount_readouts(parent: *mut c_void, top: i32) -> i32 {
    cards::sync();
    let mut y = top + 12;
    cards::each(Section::Readouts, |item| {
        if let Source::Readout(index) = item.source {
            if let Some(h) = cube_readouts::mount_one(index as usize, parent, y) {
                y += h + 12;
            }
        }
    });
    if y == top + 12 {
        top + 6
    } else {
        y + 3
    }
}

pub(super) unsafe fn mount_tools(parent: *mut c_void, mut y: i32) -> i32 {
    let b = components::backend();
    cards::each(Section::Home, |item| {
        if let Source::Tool(index) = item.source {
            item.source.with_title(|title| {
                let (object, h) = chaos_ui::wrapping_action_card(&b, parent, y, title, Some(open));
                if !object.is_null() {
                    LINKS[index as usize] = object;
                    y += h + chaos_ui::EDIT_GAP;
                }
            });
        }
    });
    y
}

unsafe extern "C" fn open(event: *mut c_void) {
    if !VISIBLE || DIRTY || !crate::core_pages::clicked(event) {
        return;
    }
    let object = platform::motion_event_object(event);
    if object.is_null() {
        return;
    }
    let Some(index) = (&*ptr::addr_of!(LINKS)).iter().position(|&p| p == object) else {
        return;
    };
    if cards::offers(index, Section::Home) {
        crate::cube_pages::open_module(index);
    }
}
