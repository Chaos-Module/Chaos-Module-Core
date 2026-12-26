// SPDX-License-Identifier: Apache-2.0
//! Exercise the N67 service against synthetic owners, directories and surfaces.
use chaos_sdk::DirectoryEntry;
use core::{ffi::c_void, mem, ptr};
#[path = "../core/src/cube_runtime/n67.rs"]
mod n67;

static mut STARTING: Option<(usize, u32)> = None;
static mut EVENT: u32 = 0;
static mut WRITABLE: usize = 0;
static mut COLOR: u32 = 0;
mod cube_intake {
    pub fn module_id(i: usize) -> Option<&'static [u8]> {
        let ids: [&[u8]; 6] = [
            b"gyro_pointer\0",
            b"floating_dot\0",
            b"quick_app_animation\0",
            b"system_appearance\0",
            b"application_management\0",
            b"screen_capture\0",
        ];
        ids.get(i).copied()
    }
}
fn owner_index(owner: u32) -> Option<usize> {
    (1..=6).contains(&owner).then(|| owner as usize - 1)
}
mod cube_pages {
    pub unsafe fn event_owner(o: u32) -> bool {
        o == super::EVENT
    }
    pub unsafe fn callback_owner(o: u32) -> bool {
        event_owner(o)
    }
}
struct Image;
impl Image {
    fn contains_writable(self, p: usize, n: usize) -> bool {
        p != 0 && p == unsafe { WRITABLE } && n == 9 * 98
    }
}
fn active(i: usize) -> Option<(Image, u32)> {
    Some((Image, i as u32 + 1))
}
mod platform {
    use super::*;
    pub unsafe fn lv_obj_set_style_bg_color(_: *mut c_void, c: u32, _: u32) {
        COLOR = c;
    }
    pub unsafe fn lv_obj_set_style_bg_opa(_: *mut c_void, _: u8, _: u32) {}
    pub mod directory {
        use super::*;
        pub fn read_cube_directory(path: &[u8], offset: u32, out: &mut [DirectoryEntry]) -> i32 {
            assert_eq!(out.len(), 9);
            assert_eq!(offset, 8);
            match path {
                b"quickapp/app" => 1,
                b"app" => 2,
                b"chaos/media" => 3,
                b"offlinelog" => 4,
                _ => -1,
            }
        }
    }
}

#[test]
fn lifecycle_and_read_scope() {
    unsafe {
        assert_eq!(n67::effect(1, 1), -13);
        STARTING = Some((0, 1));
        assert_eq!(n67::effect(1, 2), 0);
        STARTING = None;
        EVENT = 2;
        assert_eq!(n67::effect(2, 1), 0);
        assert_eq!(n67::effect(2, 3), -22);
        n67::release(1);
        assert_eq!(n67::value(n67::TOUCH), 0);
        assert_eq!(n67::value(n67::DOT), 1);
        EVENT = 3;
        for mask in 0..4 {
            assert_eq!(n67::effect(3, mask), 0);
            assert_eq!(n67::fast(true), mask & 1 != 0);
            assert_eq!(n67::fast(false), mask & 2 != 0);
        }
        n67::release(3);
        assert!(!n67::fast(false));
        EVENT = 4;
        assert_eq!(n67::effect(4, 2), 0);
        n67::background(ptr::null_mut());
        assert_eq!({ COLOR }, 0x062823);
        let mut rows = [DirectoryEntry::EMPTY; 9];
        let out = rows.as_mut_ptr();
        WRITABLE = out as usize;
        assert_eq!(n67::catalog(4, 0, 8, out), -13);
        for owner in 5..=6 {
            EVENT = owner;
            assert_eq!(n67::effect(owner, 1), -22);
            assert_eq!(n67::catalog(owner, 0, 8, ptr::null_mut()), -22);
            assert_eq!(n67::catalog(owner, 0, 1, out), -22);
            assert_eq!(n67::catalog(owner, 2, 8, out), -13);
            for source in 0..=1 {
                assert_eq!(
                    n67::catalog(owner, source, 8, out),
                    (2 * (owner - 5) + source + 1) as i32
                );
            }
        }
    }
}
#[test]
fn image_scope() {
    assert!(n67::media_path(b"chaos/media/chaos-a.png"));
    assert!(n67::media_path(b"offlinelog/chaos-a.bmp"));
    for path in [
        "offlinelog/log.txt",
        "chaos/media/chaos-../x.png",
        "app/chaos-a.png",
        "chaos/media/chaos-a.png/../data.png",
        "chaos/media/a.png",
    ] {
        assert!(!n67::media_path(path.as_bytes()));
    }
}
