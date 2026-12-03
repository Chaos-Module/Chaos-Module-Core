//! Chaos Homepage layout and lifecycle.

use core::ffi::c_void;
use crate::ui::{FeatureCard, PageContainer, TopBar};

pub const HOMEPAGE_TOPBAR: TopBar = TopBar::new("Chaos");

pub const HOMEPAGE_ENTRIES: &[FeatureCard] = &[
    FeatureCard::unavailable("device_info", "Device Info"),
    FeatureCard::unavailable("file_manager", "File Manager"),
    FeatureCard::unavailable("app_manager", "App Manager"),
    FeatureCard::unavailable("watchface_manager", "Watchface"),
    FeatureCard::unavailable("settings", "Settings"),
];

pub fn mount(root: *mut c_void) {
    let _page = PageContainer::new(root);
    let _ = HOMEPAGE_TOPBAR.title;
    let _ = HOMEPAGE_ENTRIES.len();
}

pub fn unmount(_root: *mut c_void) {
    // Release homepage-owned UI resources on exit
}
