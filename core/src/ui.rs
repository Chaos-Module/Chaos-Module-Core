//! Minimal presentation and common UI components for p67 (336x480).

use core::ffi::c_void;
use crate::platform;

pub const SCREEN_WIDTH: i32 = 336;
pub const SCREEN_HEIGHT: i32 = 480;

pub const COLOR_BG: u32 = 0x000000;
pub const COLOR_CARD_BG: u32 = 0x1A1A1A;
pub const COLOR_TEXT_PRIMARY: u32 = 0xFFFFFF;
pub const COLOR_TEXT_MUTED: u32 = 0x8E8E93;
pub const COLOR_ACCENT: u32 = 0x0A84FF;

pub struct PageContainer {
    pub root: *mut c_void,
}

impl PageContainer {
    pub fn new(root: *mut c_void) -> Self {
        if !root.is_null() {
            unsafe {
                platform::lv_obj_set_style_bg_opa(root, 255, 0);
            }
        }
        Self { root }
    }
}

pub struct TopBar {
    pub title: &'static str,
}

impl TopBar {
    pub const fn new(title: &'static str) -> Self {
        Self { title }
    }
}

pub struct FeatureCard {
    pub id: &'static str,
    pub label: &'static str,
    pub status: &'static str,
    pub available: bool,
}

impl FeatureCard {
    pub const fn unavailable(id: &'static str, label: &'static str) -> Self {
        Self {
            id,
            label,
            status: "Not Installed",
            available: false,
        }
    }
}
